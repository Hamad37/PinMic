package app.pinmic;
import java.util.ArrayList;
import java.util.Arrays;
import java.util.List;
import static app.pinmic.SessionLoop.Loss;

public final class SessionLoopTest {
    private static final long VALID = 0xB400007E12345678L;
    private static void check(boolean ok){ if(!ok)throw new AssertionError(); }
    private static class Fake implements SessionLoop.Host {
        long t;
        int calls,streams,closes;
        boolean stop,open;
        long[] results={VALID,VALID};
        int stopAfter=2;
        long liveTime=1000;
        List<Long> waits=new ArrayList<>();
        @Override public long now(){return t;}
        @Override public boolean cancelled(){return stop;}
        @Override public long connect(int ip,int pin){
            check(ip==123 && (pin==456 || pin==-1) && !open && !stop);
            long result=results[Math.min(calls++,results.length-1)];
            open=result==VALID;
            return result;
        }
        @Override public Loss transmit(long handle){
            check(open && handle==VALID && !stop);
            t+=liveTime;
            if(++streams==stopAfter)return Loss.STOPPED;
            return streams%2==0?Loss.RECORDER:Loss.NETWORK;
        }
        @Override public void close(long handle){
            check(handle==VALID && open);open=false;closes++;
        }
        @Override public void retrying(Loss reason,int attempt,long delay){
            check(!open && delay>=500 && delay<=8000);
        }
        @Override public void pause(long delay) throws InterruptedException{
            check(!open);waits.add(delay);t+=delay;
        }
        String run() throws InterruptedException{
            String out=SessionLoop.run(this,123,456);check(!open);return out;
        }
    }
    public static void main(String[] args) throws Exception{
        Fake f=new Fake();f.results=new long[]{VALID,-1,-3,-1,-1,VALID};
        check(f.run().isEmpty() && f.closes==2 && f.streams==2);
        check(f.waits.equals(Arrays.asList(500L,1000L,2000L,4000L,8000L)));
        f=new Fake();f.results=new long[]{-1};check(!f.run().isEmpty() && f.calls==1 && f.closes==0);
        f=new Fake();f.results=new long[]{-1,-3,VALID};f.stopAfter=1;
        check(SessionLoop.run(f,123,-1).isEmpty() && f.calls==3 && f.closes==1 && f.waits.equals(Arrays.asList(500L,1000L)));
        f=new Fake();f.results=new long[]{-1};
        check(SessionLoop.run(f,123,-1).equals(SessionLoop.EXPIRED) && f.streams==0 && f.t<=120000);
        f=new Fake();f.results=new long[]{-2};
        check(!SessionLoop.run(f,123,-1).isEmpty() && f.calls==1 && f.streams==0);
        f=new Fake();f.results=new long[]{VALID,-2};check(f.run().equals(SessionLoop.CODE_CHANGED) && f.calls==2 && f.closes==1);
        f=new Fake();f.results=new long[]{VALID,-3};check(f.run().equals(SessionLoop.EXPIRED) && f.calls<=21 && f.streams==1 && f.t<=121000);
        f=new Fake();f.stopAfter=999;check(f.run().equals(SessionLoop.EXPIRED) && f.calls<25 && f.closes==f.streams);
        f=new Fake(){public void pause(long ms){stop=true;}};
        check(f.run().isEmpty() && f.calls==1 && f.closes==1);
        f=new Fake(){public long connect(int ip,int pin){long h=super.connect(ip,pin);stop=true;return h;}};
        check(f.run().isEmpty() && f.streams==0 && f.closes==1);
        f=new Fake(){public long connect(int ip,int pin){if(calls>0)t+=121000;return super.connect(ip,pin);}};
        check(f.run().equals(SessionLoop.EXPIRED) && f.streams==1 && f.closes==2);
        f=new Fake(){public Loss transmit(long handle){throw new IllegalStateException();}};
        try{f.run();throw new AssertionError();}catch(IllegalStateException expected){check(f.closes==1 && !f.open);}
        f=new Fake();f.stopAfter=1001;f.liveTime=60_000;
        check(f.run().isEmpty() && f.closes==1001 && f.waits.stream().allMatch(ms->ms==500L));
        System.out.println("PASS: backoff, timeout, flapping, code change, cancellation, cleanup and 1,000 recoveries with a simulated clock");
    }
}
