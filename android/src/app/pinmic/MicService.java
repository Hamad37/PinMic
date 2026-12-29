package app.pinmic;

import android.app.*;
import android.content.*;
import android.media.*;
import android.os.*;
import java.nio.ByteBuffer;
import java.nio.Buffer;
import java.util.Arrays;
import java.util.concurrent.atomic.AtomicInteger;

/** A single foreground worker owns the Rust session and the Android recorder. */
public final class MicService extends Service implements SessionLoop.Host {
    static { System.loadLibrary("pinmic"); }
    private native long pair(int address, int code,byte[] trusted);
    private static native int push(long handle, ByteBuffer pcm, boolean visible,int voice);
    private static native void disconnect(long handle);

    static final int IDLE=0, CONNECTING=1, LIVE=2, STOPPING=3, RETRY=4;
    static final String STOP="app.pinmic.STOP";
    static volatile int state=IDLE;
    static volatile int level;
    static volatile String status="";
    static volatile MainActivity screen;
    static final AtomicInteger request=new AtomicInteger(-1);
    static volatile int remote=-1;
    private byte[] trusted;
    private volatile boolean stopping;
    private boolean destroyed;
    private final Object recording=new Object();
    private AudioRecord capture;
    private Thread worker;
    private final Handler main=new Handler(Looper.getMainLooper());
    private static final String CHANNEL="phone_mic";
    private static final int BYTES=960;
    private final ByteBuffer pcm=ByteBuffer.allocateDirect(BYTES);
    private static final String MIC_BUSY="Microphone unavailable. Close other recording apps and try again.";

    private static void change(int s,String detail){
        status=detail;state=s;
        MainActivity a=screen;
        if(a!=null)a.render();
    }
    private Notification notification(int mode){
        int flags=PendingIntent.FLAG_IMMUTABLE|PendingIntent.FLAG_UPDATE_CURRENT;
        PendingIntent open=PendingIntent.getActivity(this,0,new Intent(this,MainActivity.class),flags);
        PendingIntent stop=PendingIntent.getService(this,1,new Intent(this,MicService.class).setAction(STOP),flags);
        boolean live=mode==LIVE, retry=mode==RETRY;
        Notification.Builder b=new Notification.Builder(this,CHANNEL)
            .setSmallIcon(R.drawable.mic)
            .setContentTitle(live?"Microphone live":retry?"Reconnecting • mic off":"Connecting to PC")
            .setContentText(live?"Sending audio to your PC over Wi-Fi.":retry?
                    "Audio resumes automatically when paired. Tap Stop to cancel.":"Checking the PC connection.")
            .setContentIntent(open).setOnlyAlertOnce(true).setOngoing(true)
            .addAction(new Notification.Action.Builder((android.graphics.drawable.Icon)null,"Stop",stop).build());
        if(Build.VERSION.SDK_INT>=31)b.setForegroundServiceBehavior(Notification.FOREGROUND_SERVICE_IMMEDIATE);
        return b.build();
    }
    @Override public IBinder onBind(Intent intent){return null;}
    @Override public int onStartCommand(Intent intent,int flags,int id){
        if(intent==null || STOP.equals(intent.getAction())){
            cancel();
            if(worker==null)stopSelf();
            return START_NOT_STICKY;
        }
        if(worker!=null)return START_NOT_STICKY;
        int ip=intent.getIntExtra("ip",0),pin=intent.getIntExtra("pin",-1);
        try{
            NotificationManager nm=getSystemService(NotificationManager.class);
            nm.createNotificationChannel(new NotificationChannel(CHANNEL,"Microphone",NotificationManager.IMPORTANCE_LOW));
            startForeground(7,notification(CONNECTING));
            stopping=false;level=0;remote=-1;request.set(-1);
            change(CONNECTING,pin<0?"Authenticating your saved PC…":"Checking the pairing code…");
            worker=new Thread(()->stream(ip,pin),"PinMic capture");
            worker.start();
        }catch(RuntimeException e){
            worker=null;
            change(IDLE,"Open PinMic and allow microphone access before starting.");
            stopSelf();
        }
        return START_NOT_STICKY;
    }
    private void cancel(){
        stopping=true;
        if(worker!=null){
            change(STOPPING,"Stopping microphone…");
            worker.interrupt();
        }
        synchronized(recording){
            if(capture!=null)try{capture.stop();}catch(IllegalStateException ignored){}
        }
    }
    @Override public void onDestroy(){
        destroyed=true;
        if(worker!=null){
            cancel();
            level=0;change(IDLE,"");
        }
        super.onDestroy();
    }
    @Override public long now(){return SystemClock.elapsedRealtime();}
    @Override public boolean cancelled(){return stopping;}
    @Override public long connect(int ip,int pin){
        boolean resuming=trusted!=null || pin<0;
        byte[] key=trusted;
        if(key==null){
            if(resuming)try{key=TrustedPc.read(this);}
            catch(Exception failure){throw new CaptureError("Can’t read the saved pairing. Tap Forget PC and pair again.");}
            else key=new byte[32];
        }
        long result=pair(ip,resuming?-1:pin,key);
        if(result==PairResult.BAD_CODE && resuming)
            throw new CaptureError("Pairing changed. Tap Forget PC and enter the new code.");
        if(PairResult.session(result)!=0){
            trusted=key;
            if(!resuming){
                try{
                    if(!TrustedPc.save(this,key))throw new IllegalStateException();
                }catch(Exception failure){
                    disconnect(result);
                    throw new CaptureError("Android couldn’t save the pairing. Unlock the phone and try again.");
                }
            }
        }
        return result;
    }
    @Override public void close(long handle){disconnect(handle);}
    @Override public void pause(long ms) throws InterruptedException {Thread.sleep(ms);}
    @Override public void retrying(SessionLoop.Loss reason,int attempt,long delay){
        main.post(()->{
            if(stopping || destroyed)return;
            // The microphone foreground service remains active. The recorder has
            // already been released. Do not refresh a background notification per try.
            if(state!=RETRY)startForeground(7,notification(RETRY));
            level=0;
            String why=reason==SessionLoop.Loss.RECORDER?"Recording interrupted.":"Waiting for your PC.";
            change(RETRY,why+" Mic off. Retry "+attempt+" in "+(delay<1000?"0.5":Long.toString(delay/1000))+" s.");
        });
    }
    private static final class CaptureError extends RuntimeException{
        CaptureError(String msg){super(msg);}
    }
    @Override public SessionLoop.Loss transmit(long handle){
        int min=AudioRecord.getMinBufferSize(48000,AudioFormat.CHANNEL_IN_MONO,AudioFormat.ENCODING_PCM_16BIT);
        if(min<1)throw new CaptureError("This device can’t record at 48 kHz.");
        // Prefer a full-band microphone path without stacking a phone voice
        // processor on top of the PC denoiser. Fall back for vendor hardware.
        String raw=getSystemService(AudioManager.class).getProperty(AudioManager.PROPERTY_SUPPORT_AUDIO_SOURCE_UNPROCESSED);
        int preferred="true".equalsIgnoreCase(raw)?MediaRecorder.AudioSource.UNPROCESSED:MediaRecorder.AudioSource.VOICE_RECOGNITION;
        AudioRecord rec=openRecorder(preferred,Math.max(min*2,4*BYTES));
        try{
            if(rec.getState()!=AudioRecord.STATE_INITIALIZED)throw new CaptureError(MIC_BUSY);
            synchronized(recording){
                if(stopping)return SessionLoop.Loss.STOPPED;
                rec.startRecording();
                capture=rec;
            }
            if(rec.getRecordingState()!=AudioRecord.RECORDSTATE_RECORDING)throw new CaptureError(MIC_BUSY);
            main.post(()->{
                if(!stopping && !destroyed){
                    startForeground(7,notification(LIVE));
                    change(LIVE,"Encrypted audio is going to your PC.");
                }
            });
            while(!stopping){
                // Blocking reads provide the clock. Reuse one direct buffer. Only
                // a rare short read needs a sliced view for the remainder.
                int filled=0;
                ((Buffer)pcm).clear();
                while(filled<BYTES){
                    ByteBuffer into=pcm;
                    if(filled>0){
                        ((Buffer)pcm).position(filled);
                        into=pcm.slice();
                    }
                    int n=rec.read(into,BYTES-filled,AudioRecord.READ_BLOCKING);
                    if(stopping)return SessionLoop.Loss.STOPPED;
                    if(n==AudioRecord.ERROR_BAD_VALUE)throw new CaptureError(MIC_BUSY);
                    if(n<=0)return SessionLoop.Loss.RECORDER;
                    filled+=n;
                }
                ((Buffer)pcm).rewind();
                MainActivity a=screen;
                int report=push(handle,pcm,a!=null,request.getAndSet(-1));
                if(report<0)return SessionLoop.Loss.NETWORK;
                if(report!=Integer.MAX_VALUE && a!=null){
                    int peak=report&65535;
                    if(peak!=level){level=peak;a.meter.postInvalidate();}
                    int voice=report>>>16;
                    if(voice<8192 && voice!=remote){
                        remote=voice;
                        main.post(()->{if(screen==a)a.updateVoice();});
                    }
                }
            }
            return SessionLoop.Loss.STOPPED;
        }finally{
            synchronized(recording){capture=null;}
            try{rec.stop();}catch(IllegalStateException ignored){}
            rec.release();
        }
    }
    private AudioRecord openRecorder(int source,int size){
        try{
            AudioRecord r=new AudioRecord(source,48000,AudioFormat.CHANNEL_IN_MONO,AudioFormat.ENCODING_PCM_16BIT,size);
            if(r.getState()==AudioRecord.STATE_INITIALIZED)return r;
            r.release();
        }catch(IllegalArgumentException ignored){}
        return new AudioRecord(MediaRecorder.AudioSource.MIC,48000,AudioFormat.CHANNEL_IN_MONO,
                AudioFormat.ENCODING_PCM_16BIT,size);
    }
    private void stream(int ip,int pin){
        String error="";
        try{
            android.os.Process.setThreadPriority(android.os.Process.THREAD_PRIORITY_AUDIO);
            error=SessionLoop.run(this,ip,pin);
        }catch(InterruptedException e){
            Thread.currentThread().interrupt();
        }catch(CaptureError e){
            error=e.getMessage();
        }catch(SecurityException e){
            error="Allow microphone access in Android settings.";
        }catch(RuntimeException e){
            error=MIC_BUSY;
        }finally{
            if(trusted!=null)Arrays.fill(trusted,(byte)0);
            trusted=null;
            final String result=error;
            main.post(()->{
                if(destroyed)return;
                worker=null;
                stopForeground(STOP_FOREGROUND_REMOVE);
                level=0;
                change(IDLE,stopping?"":result);
                stopSelf();
            });
        }
    }
}
