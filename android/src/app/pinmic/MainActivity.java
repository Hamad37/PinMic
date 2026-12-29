package app.pinmic;

import android.Manifest;
import android.app.*;
import android.content.*;
import android.content.pm.PackageManager;
import android.graphics.*;
import android.graphics.drawable.GradientDrawable;
import android.graphics.drawable.RippleDrawable;
import android.content.res.ColorStateList;
import android.os.*;
import android.text.*;
import android.text.method.DigitsKeyListener;
import android.view.*;
import android.view.inputmethod.*;
import android.widget.*;

public final class MainActivity extends Activity {
    static final int BG=0xff10171c, PANEL=0xff1d2a31, DIM=0xffa3b7bc, WHITE=0xfff5faf9, MINT=0xff6defca, PEACH=0xffffb595;
    private LinearLayout body,form,live;
    private VoicePanel controls;
    private TextView codeLabel,forget;
    private Switch automatic;
    private boolean autoLaunch;
    private EditText host,code;
    private TextView title,subtitle,badge,action,note,pc;
    Meter meter;
    private boolean waiting=false;
    private int dp(int v){return Math.round(v*getResources().getDisplayMetrics().density);}
    private GradientDrawable shape(int color,int radius){
        GradientDrawable d=new GradientDrawable();
        d.setColor(color);d.setCornerRadius(dp(radius));
        return d;
    }
    private void add(LinearLayout root,View view,int margin,int h){
        LinearLayout.LayoutParams p=new LinearLayout.LayoutParams(-1,h<0?-2:dp(h));
        p.topMargin=dp(margin);root.addView(view,p);
    }
    private TextView label(LinearLayout root,String value,int size,int color,boolean bold,int top){
        TextView v=new TextView(this);
        v.setText(value);v.setTextSize(size);v.setTextColor(color);
        if(bold)v.setTypeface(Typeface.create("sans-serif-medium",Typeface.NORMAL));
        v.setLineSpacing(dp(1),1f);
        if(root!=null)add(root,v,top,-1);
        return v;
    }
    private EditText field(String caption,String hint,boolean pin){
        TextView t=label(form,caption,14,DIM,true,19);
        if(pin)codeLabel=t;
        EditText e=new EditText(this);
        e.setSingleLine(true);e.setTextColor(WHITE);e.setHintTextColor(0xff82959c);
        e.setTextSize(21);e.setHint(hint);e.setPadding(dp(16),0,dp(16),0);
        e.setBackground(shape(PANEL,14));
        e.setKeyListener(DigitsKeyListener.getInstance(pin?"0123456789":"0123456789."));
        e.setRawInputType(pin?InputType.TYPE_CLASS_NUMBER:InputType.TYPE_CLASS_PHONE);
        e.setFilters(new InputFilter[]{new InputFilter.LengthFilter(pin?8:15)});
        e.setImeOptions(pin?EditorInfo.IME_ACTION_DONE:EditorInfo.IME_ACTION_NEXT);
        e.setImportantForAutofill(View.IMPORTANT_FOR_AUTOFILL_NO);
        if(pin)e.setLetterSpacing(.13f);
        add(form,e,7,59);return e;
    }
    @Override protected void onCreate(Bundle saved){
        super.onCreate(saved);
        autoLaunch=saved==null && Intent.ACTION_MAIN.equals(getIntent().getAction());
        ScrollView scroll=new ScrollView(this);
        scroll.setBackgroundColor(BG);scroll.setFillViewport(true);
        body=new LinearLayout(this);body.setOrientation(LinearLayout.VERTICAL);
        body.setPadding(dp(24),dp(26),dp(24),dp(30));
        body.setFocusableInTouchMode(true);
        scroll.addView(body,new ScrollView.LayoutParams(-1,-2));
        if(Build.VERSION.SDK_INT>=35)scroll.setOnApplyWindowInsetsListener((v,insets)->{
            Insets b=insets.getInsets(WindowInsets.Type.systemBars()|WindowInsets.Type.displayCutout()|WindowInsets.Type.ime());
            v.setPadding(b.left,b.top,b.right,b.bottom);
            return insets;
        });
        LinearLayout row=new LinearLayout(this);row.setGravity(Gravity.CENTER_VERTICAL);
        ImageView mark=new ImageView(this);mark.setImageResource(R.drawable.pin);
        row.addView(mark,new LinearLayout.LayoutParams(dp(40),dp(40)));
        TextView brand=label(null,"PinMic",25,WHITE,true,0);
        brand.setPadding(dp(11),0,0,0);
        row.addView(brand,new LinearLayout.LayoutParams(0,-2,1));
        badge=label(null,"",12,MINT,true,0);
        badge.setBackground(shape(PANEL,20));badge.setGravity(Gravity.CENTER);
        row.addView(badge,new LinearLayout.LayoutParams(dp(84),dp(32)));
        add(body,row,0,-1);
        title=label(body,"",27,WHITE,true,34);
        subtitle=label(body,"",16,DIM,false,8);
        form=new LinearLayout(this);form.setOrientation(LinearLayout.VERTICAL);add(body,form,8,-1);
        host=field("PC address","192.168.1.10",false);
        code=field("Pairing code","8 digits",true);
        host.setText(getSharedPreferences("local",0).getString("ip",""));
        if(saved!=null)host.setText(saved.getString("host",""));
        host.setOnEditorActionListener((v,what,ev)->{
            if(what==EditorInfo.IME_ACTION_NEXT){code.requestFocus();return true;}
            if(what==EditorInfo.IME_ACTION_DONE){press();return true;}
            return false;
        });
        code.setOnEditorActionListener((v,what,ev)->{if(what==EditorInfo.IME_ACTION_DONE){press();return true;}return false;});
        live=new LinearLayout(this);live.setOrientation(LinearLayout.VERTICAL);
        live.setBackground(shape(PANEL,16));live.setPadding(dp(18),dp(18),dp(18),dp(18));
        add(body,live,18,-1);
        pc=label(live,"",15,WHITE,true,0);
        meter=new Meter(this);add(live,meter,8,42);
        label(live,"48 kHz mono   /   Wi-Fi",14,DIM,false,6);
        action=label(null,"Start microphone",18,BG,true,0);
        action.setGravity(Gravity.CENTER);action.setFocusable(true);
        action.setOnClickListener(v->press());add(body,action,18,55);
        controls=new VoicePanel(this);add(body,controls,18,-1);
        note=label(body,"",14,DIM,false,15);note.setAccessibilityLiveRegion(View.ACCESSIBILITY_LIVE_REGION_POLITE);
        automatic=new Switch(this);automatic.setText("Start mic on opening");automatic.setTextColor(WHITE);
        automatic.setChecked(TrustedPc.auto(this));automatic.setTextSize(16);
        automatic.setOnCheckedChangeListener((v,b)->TrustedPc.auto(this,b));add(body,automatic,9,48);
        forget=label(null,"Forget PC",15,PEACH,true,0);
        forget.setFocusable(true);forget.setGravity(Gravity.CENTER);
        forget.setOnClickListener(v->new AlertDialog.Builder(this).setTitle("Forget this PC?")
            .setMessage("You’ll need the code in the Windows app to pair again.")
            .setNegativeButton("Cancel",null).setPositiveButton("Forget",(dialog,which)->{
                TrustedPc.forget(this);code.setText("");MicService.status="";autoLaunch=false;render();
            }).show());
        add(body,forget,2,46);
        setContentView(scroll);
    }
    @Override protected void onSaveInstanceState(Bundle out){
        out.putString("host",host.getText().toString());
        super.onSaveInstanceState(out);
    }
    @Override protected void onNewIntent(Intent intent){
        super.onNewIntent(intent);setIntent(intent);
        autoLaunch=Intent.ACTION_MAIN.equals(intent.getAction());
    }
    @Override protected void onResume(){super.onResume();MicService.screen=this;render();}
    @Override protected void onPostResume(){
        super.onPostResume();
        boolean launch=autoLaunch;autoLaunch=false;
        if(launch && TrustedPc.saved(this) && TrustedPc.auto(this) && MicService.state==MicService.IDLE
            && checkSelfPermission(Manifest.permission.RECORD_AUDIO)==PackageManager.PERMISSION_GRANTED)press();
    }
    @Override protected void onPause(){MicService.screen=null;super.onPause();}
    private void problem(String s){note.setTextColor(PEACH);note.setText(s);}
    void updateVoice(){controls.display(MicService.remote);}
    void render(){
        int s=MicService.state;
        boolean idle=s==MicService.IDLE,active=s==MicService.LIVE,retry=s==MicService.RETRY;
        boolean known=TrustedPc.saved(this);
        host.setImeOptions(known?EditorInfo.IME_ACTION_DONE:EditorInfo.IME_ACTION_NEXT);
        codeLabel.setVisibility(known?View.GONE:View.VISIBLE);
        code.setVisibility(known?View.GONE:View.VISIBLE);
        if(known)code.setText("");
        forget.setVisibility(idle&&known?View.VISIBLE:View.GONE);
        automatic.setVisibility(idle || active?View.VISIBLE:View.GONE);
        waiting=false;
        badge.setTextColor(retry?PEACH:MINT);
        badge.setText(idle?"READY":active?"LIVE":retry?"MIC OFF":s==MicService.STOPPING?"ENDING":"PAIRING");
        title.setText(idle?(known?"Your PC is saved":"Connect to your PC"):active?"Microphone live":retry?"Reconnecting…":s==MicService.STOPPING?"Stopping…":"Connecting…");
        subtitle.setText(idle?(known?"Open PinMic on your PC to use the microphone.":"Enter the address and code from Windows once to save this PC."):MicService.status);
        form.setVisibility(idle?View.VISIBLE:View.GONE);
        live.setVisibility(idle?View.GONE:View.VISIBLE);
        pc.setText("PC    "+getSharedPreferences("local",0).getString("ip",""));
        action.setText(idle?"Start microphone":active?"Stop microphone":retry?"Stop reconnecting":"Cancel");
        action.setEnabled(s!=MicService.STOPPING);
        action.setBackground(new RippleDrawable(ColorStateList.valueOf(0x40000000),shape(idle?MINT:PEACH,17),null));
        note.setTextColor(DIM);
        updateVoice();
        note.setText(idle?"With this switch on, opening PinMic starts the mic once your saved PC connects.":active?
            "Voice settings sync with Windows. Turn suppression down if your voice sounds muffled.":retry?
            "Recording is paused. Keep PinMic open on your PC. The mic will resume automatically if it reconnects within two minutes.":"");
        if(idle&&!MicService.status.isEmpty())problem(MicService.status);
        meter.invalidate();
    }
    private static Integer address(String s){
        String[] parts=s.split("\\.",-1);if(parts.length!=4)return null;
        int ip=0;
        for(String part:parts){
            if(part.isEmpty()||part.length()>3)return null;
            int n=Integer.parseInt(part);if(n>255)return null;
            ip=(ip<<8)|n;
        }
        if((ip>>>24)==10||(ip>>>20)==0xac1||(ip>>>16)==0xc0a8||(ip>>>16)==0xa9fe)return ip;
        return null;
    }
    private void press(){
        if(waiting)return;
        if(MicService.state!=MicService.IDLE){
            startService(new Intent(this,MicService.class).setAction(MicService.STOP));return;
        }
        boolean known=TrustedPc.saved(this);
        String ip=host.getText().toString(),pin=code.getText().toString();
        Integer addr=address(ip);
        if(addr==null){problem("Enter the private IPv4 address shown on the PC.");host.requestFocus();return;}
        if(!known&&pin.length()!=8){problem("Enter all eight digits of the pairing code.");code.requestFocus();return;}
        getSystemService(InputMethodManager.class).hideSoftInputFromWindow(code.getWindowToken(),0);
        if(checkSelfPermission(Manifest.permission.RECORD_AUDIO)!=PackageManager.PERMISSION_GRANTED){
            String[] p=Build.VERSION.SDK_INT>=33?new String[]{Manifest.permission.RECORD_AUDIO,Manifest.permission.POST_NOTIFICATIONS}:
                new String[]{Manifest.permission.RECORD_AUDIO};
            requestPermissions(p,10);return;
        }
        getSharedPreferences("local",0).edit().putString("ip",ip).apply();
        try{
            waiting=true;action.setEnabled(false);
            startForegroundService(new Intent(this,MicService.class).putExtra("ip",addr.intValue()).putExtra("pin",known?-1:Integer.parseInt(pin)));
        }catch(RuntimeException e){waiting=false;action.setEnabled(true);problem("Android blocked microphone startup. Reopen PinMic and try again.");}
    }
    @Override public void onRequestPermissionsResult(int request,String[] permissions,int[] result){
        super.onRequestPermissionsResult(request,permissions,result);
        if(request==10){
            if(checkSelfPermission(Manifest.permission.RECORD_AUDIO)==PackageManager.PERMISSION_GRANTED)press();
            else {MicService.status="Microphone permission is required. Allow it in Settings › Apps › PinMic.";problem(MicService.status);}
        }
    }
    final class Meter extends View{
        private final Paint paint=new Paint(Paint.ANTI_ALIAS_FLAG);
        Meter(Context c){super(c);setContentDescription("Microphone input level");}
        @Override protected void onDraw(Canvas c){
            float step=getWidth()/24f,top=dp(6),bottom=getHeight()-dp(6);
            float lit=(float)Math.sqrt(MicService.level/32768.0)*24;
            for(int i=0;i<24;i++){
                paint.setColor(i<lit?MINT:0xff36474f);
                c.drawRoundRect(i*step,top,(i+1)*step-dp(3),bottom,dp(3),dp(3),paint);
            }
        }
    }
}
