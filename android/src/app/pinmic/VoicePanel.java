package app.pinmic;

import android.content.Context;
import android.graphics.Typeface;
import android.graphics.drawable.GradientDrawable;
import android.os.SystemClock;
import android.view.Gravity;
import android.widget.*;

import static app.pinmic.MainActivity.*;

/** Live remote for the Windows audio processor. The PC is the settings owner. */
final class VoicePanel extends LinearLayout {
    private final SeekBar gain,noise;
    private final TextView gainValue,noiseValue;
    private final TextView[] preset=new TextView[3];
    private static final int[] STEPS={6,15,22};
    private final Switch clarity;
    private boolean rendering,dragging;
    private long lastChange;
    private int dp(int v){return Math.round(v*getResources().getDisplayMetrics().density);}
    private TextView text(String value,int size,int color){
        TextView t=new TextView(getContext());
        t.setText(value);t.setTextSize(size);t.setTextColor(color);
        t.setTypeface(Typeface.create("sans-serif-medium",Typeface.NORMAL));return t;
    }
    private TextView heading(String label){
        LinearLayout row=new LinearLayout(getContext());
        row.setGravity(Gravity.CENTER_VERTICAL);
        row.addView(text(label,16,WHITE),new LayoutParams(0,-2,1));
        TextView value=text("",15,MINT);row.addView(value);
        addView(row,new LayoutParams(-1,dp(28)));return value;
    }
    private SeekBar slider(int max,String label){
        SeekBar s=new SeekBar(getContext());s.setMax(max);
        s.setContentDescription(label);
        s.setOnSeekBarChangeListener(new SeekBar.OnSeekBarChangeListener(){
            @Override public void onStartTrackingTouch(SeekBar v){dragging=true;}
            @Override public void onStopTrackingTouch(SeekBar v){dragging=false;send();}
            @Override public void onProgressChanged(SeekBar v,int n,boolean user){if(user)send();}
        });
        addView(s,new LayoutParams(-1,dp(44)));return s;
    }
    VoicePanel(Context context){
        super(context);setOrientation(VERTICAL);
        gainValue=heading("Mic gain");
        gain=slider(30,"Mic gain");
        LinearLayout buttons=new LinearLayout(context);
        for(int i=0;i<3;i++){
            TextView t=text(new String[]{"Low","Medium","High"}[i],15,WHITE);
            preset[i]=t;
            t.setGravity(Gravity.CENTER);
            t.setFocusable(true);
            int index=i;
            t.setOnClickListener(v->{gain.setProgress(STEPS[index]);send();});
            LayoutParams p=new LayoutParams(0,dp(44),1);
            if(i>0)p.leftMargin=dp(8);
            buttons.addView(t,p);
        }
        addView(buttons,new LayoutParams(-1,dp(58)));
        noiseValue=heading("Noise suppression");
        noise=slider(100,"Noise suppression");
        clarity=new Switch(context);clarity.setText("Voice clarity");clarity.setTextColor(WHITE);
        clarity.setTextSize(16);clarity.setSwitchPadding(dp(14));
        clarity.setOnCheckedChangeListener((v,b)->{if(!rendering)send();});
        addView(clarity,new LayoutParams(-1,dp(46)));
        setVisibility(GONE);
    }
    private void showValues(){
        int g=gain.getProgress()-12;
        gainValue.setText((g>0?"+":"")+g+" dB");
        noiseValue.setText(noise.getProgress()==0?"Off":noise.getProgress()+"%");
        for(int i=0;i<3;i++){
            boolean selected=gain.getProgress()==STEPS[i];
            if(preset[i].getBackground()!=null && preset[i].isSelected()==selected)continue;
            GradientDrawable d=new GradientDrawable();d.setCornerRadius(dp(12));d.setColor(selected?MINT:PANEL);
            preset[i].setBackground(d);preset[i].setTextColor(selected?BG:WHITE);preset[i].setSelected(selected);
        }
    }
    private final Runnable refresh=()->display(MicService.remote);
    private void send(){
        if(rendering || MicService.state!=MicService.LIVE)return;
        lastChange=SystemClock.elapsedRealtime();
        MicService.request.set(gain.getProgress()|(noise.getProgress()<<5)|(clarity.isChecked()?4096:0));
        showValues();
        removeCallbacks(refresh);postDelayed(refresh,900);
    }
    void display(int word){
        if(MicService.state!=MicService.LIVE || word<0){setVisibility(GONE);return;}
        setVisibility(VISIBLE);
        if(dragging || SystemClock.elapsedRealtime()-lastChange<650)return;
        rendering=true;
        gain.setProgress(word&31);noise.setProgress((word>>5)&127);clarity.setChecked((word&4096)!=0);
        rendering=false;showValues();
    }
}