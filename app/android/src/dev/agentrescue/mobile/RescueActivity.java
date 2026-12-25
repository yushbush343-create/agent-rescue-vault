package dev.agentrescue.mobile;

import android.app.Activity;
import android.os.Bundle;
import android.content.res.Configuration;
import android.graphics.Color;
import android.graphics.Canvas;
import android.graphics.Paint;
import android.graphics.Path;
import android.graphics.RectF;
import android.graphics.PixelFormat;
import android.graphics.ColorFilter;
import android.graphics.drawable.Drawable;
import android.graphics.Typeface;
import android.graphics.drawable.GradientDrawable;
import android.graphics.drawable.RippleDrawable;
import android.content.res.ColorStateList;
import android.view.Gravity;
import android.view.View;
import android.view.WindowInsets;
import android.view.WindowManager;
import android.text.InputType;
import android.text.InputFilter;
import android.text.Spanned;
import android.text.SpannableString;
import android.text.style.ForegroundColorSpan;
import android.text.style.StyleSpan;
import android.text.style.RelativeSizeSpan;
import android.widget.Button;
import android.widget.EditText;
import android.widget.LinearLayout;
import android.widget.ScrollView;
import android.widget.TextView;
import android.widget.Toast;

/** Android lifecycle, concrete native widgets and callback bridge only.
 * All screen selection, state, validation and domain operations live in Rust.
 */
public final class RescueActivity extends Activity {
    static { System.loadLibrary("rescue_android"); }
    private native long nativeCreate(String privatePath, boolean systemDark);
    private native void nativeAction(long session, int action, String value);
    private native void nativeConfiguration(long session, boolean systemDark);
    private native void nativeDestroy(long session);
    private native boolean nativeBack(long session);
    private native void nativeResume(long session);
    private long session;
    private LinearLayout content;
    private EditText input;
    private boolean dark;
    private int foreground;
    private int secondary;
    private int panel;
    private int accent;
    private boolean systemDark() {
        return (getResources().getConfiguration().uiMode & Configuration.UI_MODE_NIGHT_MASK) == Configuration.UI_MODE_NIGHT_YES;
    }
    @Override public void onCreate(Bundle state) {
        super.onCreate(state);
        getWindow().setSoftInputMode(WindowManager.LayoutParams.SOFT_INPUT_ADJUST_RESIZE);
        session = nativeCreate(getFilesDir().getAbsolutePath(), systemDark());
    }
    @Override public void onConfigurationChanged(Configuration configuration) {
        super.onConfigurationChanged(configuration);
        if (session != 0) nativeConfiguration(session, systemDark());
    }
    @Override public void onResume() {
        super.onResume();
        if (session != 0) nativeResume(session);
    }
    @Override public void onBackPressed() {
        if (session == 0 || !nativeBack(session)) super.onBackPressed();
    }
    @Override public void onDestroy() {
        if (session != 0) {
            nativeDestroy(session);
            session = 0;
        }
        super.onDestroy();
    }
    private int dp(float val) {
        return Math.round(val * getResources().getDisplayMetrics().density);
    }
    private int bg, border, onAccent, mutedPanel;
    private LinearLayout root, nav, metricRow, toolbar;
    private int metricCount;
    private GradientDrawable surface(int fill, int stroke, float radius) {
        GradientDrawable g = new GradientDrawable();
        g.setColor(fill); g.setCornerRadius(dp(radius));
        if (stroke != 0) g.setStroke(dp(1),stroke);
        return g;
    }
    private RippleDrawable interactive(int fill,int stroke,float radius) {
        android.graphics.drawable.StateListDrawable states=new android.graphics.drawable.StateListDrawable();
        states.addState(new int[]{android.R.attr.state_focused},surface(fill,accent,radius));
        states.addState(new int[]{},surface(fill,stroke,radius));
        return new RippleDrawable(ColorStateList.valueOf(dark ? 0x337fffff : 0x22000000),
            states,surface(Color.WHITE,0,radius));
    }
    private TextView label(String value,float size,int color,boolean medium) {
        TextView t=new TextView(this);
        t.setText(value); t.setTextSize(size); t.setTextColor(color);
        t.setTypeface(Typeface.create(medium ? "sans-serif-medium" : "sans-serif",Typeface.NORMAL));
        t.setIncludeFontPadding(false);
        t.setLineSpacing(dp(3),1f);
        return t;
    }
    private LinearLayout vertical() {
        LinearLayout v=new LinearLayout(this);v.setOrientation(LinearLayout.VERTICAL);return v;
    }
    private void space(LinearLayout parent,int amount) {
        View spacer=new View(this); parent.addView(spacer,new LinearLayout.LayoutParams(-1,dp(amount)));
        spacer.setImportantForAccessibility(View.IMPORTANT_FOR_ACCESSIBILITY_NO);
    }
    private void divider(LinearLayout parent) {
        View line=new View(this); line.setBackgroundColor(border);parent.addView(line,new LinearLayout.LayoutParams(-1,dp(1)));
        line.setImportantForAccessibility(View.IMPORTANT_FOR_ACCESSIBILITY_NO);
    }
    // Rust decides what is presented; Android handles keyboard, widgets and drawing.
    private void beginScreen(boolean isDark, String title) {
        dark=isDark;
        bg=dark?0xff111419:0xfff2f4f5;
        panel=dark?0xff1a2027:0xffffffff;
        mutedPanel=dark?0xff28332f:0xffe0ece6;
        border=dark?0xff353e49:0xffcbd3d9;
        foreground=dark?0xffeef1f5:0xff1a222c;
        secondary=dark?0xffb0bac6:0xff4f5b69;
        accent=dark?0xffb8ecc7:0xff255f43;
        onAccent=dark?0xff10251d:0xffffffff;
        getWindow().setStatusBarColor(bg);getWindow().setNavigationBarColor(bg);
        getWindow().getDecorView().setSystemUiVisibility(dark?0:View.SYSTEM_UI_FLAG_LIGHT_STATUS_BAR|View.SYSTEM_UI_FLAG_LIGHT_NAVIGATION_BAR);
        root=vertical();root.setBackgroundColor(bg);
        root.setOnApplyWindowInsetsListener(new View.OnApplyWindowInsetsListener(){
            @Override public WindowInsets onApplyWindowInsets(View view, WindowInsets insets){
                view.setPadding(insets.getSystemWindowInsetLeft(),insets.getSystemWindowInsetTop(),insets.getSystemWindowInsetRight(),insets.getSystemWindowInsetBottom());
                return insets;
            }
        });
        toolbar=new LinearLayout(this);toolbar.setGravity(Gravity.CENTER_VERTICAL);toolbar.setPadding(dp(20),dp(9),dp(16),dp(9));
        android.widget.ImageView mark=new android.widget.ImageView(this);mark.setImageDrawable(new RescueIcon("brand",accent,28));mark.setImportantForAccessibility(View.IMPORTANT_FOR_ACCESSIBILITY_NO);
        toolbar.addView(mark,new LinearLayout.LayoutParams(dp(32),dp(32)));
        TextView brand=label("Agent Rescue",18,foreground,true);
        LinearLayout.LayoutParams brandParams=new LinearLayout.LayoutParams(0,-2,1);brandParams.leftMargin=dp(10);
        toolbar.addView(brand,brandParams);

        root.addView(toolbar,new LinearLayout.LayoutParams(-1,-2));divider(root);
        ScrollView scroll=new ScrollView(this);scroll.setFillViewport(true);scroll.setClipToPadding(false);
        content=vertical();int gutter=getResources().getConfiguration().screenWidthDp>=600?32:20;content.setPadding(dp(gutter),dp(20),dp(gutter),dp(24));content.setFocusableInTouchMode(true);
        TextView page=label(title,33,foreground,true);if(android.os.Build.VERSION.SDK_INT>=28)page.setAccessibilityHeading(true);
        content.addView(page,new LinearLayout.LayoutParams(-1,-2));space(content,9);
        scroll.addView(content,new ScrollView.LayoutParams(-1,-2));root.addView(scroll,new LinearLayout.LayoutParams(-1,0,1));
        nav=new LinearLayout(this);nav.setGravity(Gravity.CENTER);nav.setPadding(dp(8),dp(7),dp(8),dp(7));
        nav.setBackground(surface(panel,border,0));nav.setVisibility(View.GONE);
        root.addView(nav,new LinearLayout.LayoutParams(-1,-2));
        input=null;metricRow=null;metricCount=0;setContentView(root);root.requestApplyInsets();
    }
    private void addText(String value,int role) {
        metricRow=null;metricCount=0;
        if(role==2){space(content,20);}
        TextView text=label(value,role==2?14:role==3?25:role==4?22:role==1?14:16,role==1?secondary:foreground,role>=2);
        if(role==2){text.setLetterSpacing(.035f);}
        if(role>=2&&android.os.Build.VERSION.SDK_INT>=28)text.setAccessibilityHeading(true);
        text.setPadding(0,dp(role==3?12:4),0,dp(role==2?9:4));
        content.addView(text,new LinearLayout.LayoutParams(-1,-2));
    }
    private void addMetric(String title,String value) {
        if(metricRow==null||metricCount>=2){
            metricRow=new LinearLayout(this);metricRow.setOrientation(LinearLayout.HORIZONTAL);
            LinearLayout.LayoutParams row=new LinearLayout.LayoutParams(-1,-2);row.topMargin=dp(10);
            content.addView(metricRow,row);metricCount=0;
        }
        LinearLayout tile=vertical();tile.setPadding(dp(14),dp(14),dp(14),dp(14));tile.setBackground(surface(panel,border,8));
        TextView number=label(value,29,accent,true);number.setTypeface(Typeface.create("monospace",Typeface.NORMAL));
        tile.addView(number,new LinearLayout.LayoutParams(-1,-2));space(tile,6);
        tile.addView(label(title,13,secondary,true),new LinearLayout.LayoutParams(-1,-2));
        LinearLayout.LayoutParams tileParams=new LinearLayout.LayoutParams(0,-2,1);
        if(metricCount==1)tileParams.leftMargin=dp(10);
        metricRow.addView(tile,tileParams);metricCount++;
    }
    private View.OnClickListener click(final int action) {
        return new View.OnClickListener(){@Override public void onClick(View view){
            if(session!=0)nativeAction(session,action,input==null?"":input.getText().toString());
        }};
    }
    private void addRow(int action,String title,String detail,String badge) {
        metricRow=null;metricCount=0;
        // TextView and compound layout retain standard talkback semantics; a single
        // native Button is the actionable row, with title and metadata on separate lines.
        Button row=new Button(this);row.setAllCaps(false);
        String description=title+"\n"+detail+"  ·  "+badge;
        SpannableString styled=new SpannableString(description);
        if(!title.isEmpty()){
            styled.setSpan(new StyleSpan(Typeface.BOLD),0,title.length(),Spanned.SPAN_EXCLUSIVE_EXCLUSIVE);
            styled.setSpan(new RelativeSizeSpan(1.12f),0,title.length(),Spanned.SPAN_EXCLUSIVE_EXCLUSIVE);
        }
        styled.setSpan(new ForegroundColorSpan(secondary),title.length()+1,description.length(),Spanned.SPAN_EXCLUSIVE_EXCLUSIVE);
        row.setText(styled);row.setContentDescription(description);
        row.setTextSize(15);row.setTextColor(foreground);row.setGravity(Gravity.START|Gravity.CENTER_VERTICAL);
        row.setTypeface(Typeface.create("sans-serif",Typeface.NORMAL));row.setPadding(dp(16),dp(14),dp(16),dp(14));
        row.setMinHeight(dp(76));row.setMinimumHeight(dp(76));row.setMaxLines(8);
        row.setBackground(interactive(panel,border,6));row.setBackgroundTintList(null);
        row.setCompoundDrawablesRelativeWithIntrinsicBounds(null,null,new RescueIcon("chevron",secondary,20),null);row.setCompoundDrawablePadding(dp(8));
        LinearLayout.LayoutParams r=new LinearLayout.LayoutParams(-1,-2);r.topMargin=dp(9);
        row.setOnClickListener(click(action));content.addView(row,r);
    }
    private void addInput(String title,String value,boolean numeric) {
        metricRow=null;metricCount=0;space(content,14);
        TextView fieldLabel=label(title,14,secondary,true);
        input=new EditText(this);input.setId(View.generateViewId());input.setSingleLine(true);
        input.setFilters(new InputFilter[]{new InputFilter(){
            @Override public CharSequence filter(CharSequence source,int start,int end,Spanned dest,int dstart,int dend){
                if(dest.length()-(dend-dstart)+(end-start)>1024){
                    Toast.makeText(RescueActivity.this,"Input too long; text was not inserted",Toast.LENGTH_SHORT).show();
                    return dest.subSequence(dstart,dend);
                }return null;
            }
        }});
        input.setInputType(numeric?InputType.TYPE_CLASS_NUMBER:InputType.TYPE_CLASS_TEXT|InputType.TYPE_TEXT_FLAG_CAP_SENTENCES);
        input.setTextColor(foreground);input.setHintTextColor(secondary);input.setBackground(surface(panel,border,10));
        input.setTextSize(17);input.setText(value);input.setHint(numeric?"0–100":"Enter name");
        input.setMinHeight(dp(56));input.setPadding(dp(14),dp(12),dp(14),dp(12));
        fieldLabel.setLabelFor(input.getId());
        content.addView(fieldLabel,new LinearLayout.LayoutParams(-1,-2));space(content,8);
        content.addView(input,new LinearLayout.LayoutParams(-1,-2));space(content,14);
    }
    private void addButton(int action,String title,boolean primary) {
        metricRow=null;metricCount=0;
        Button button=new Button(this);button.setAllCaps(false);button.setText(title);button.setTextSize(15);
        button.setTextColor(primary?onAccent:foreground);button.setTypeface(Typeface.create("sans-serif-medium",Typeface.NORMAL));
        button.setMinHeight(dp(50));button.setMinimumHeight(dp(50));button.setPadding(dp(16),dp(11),dp(16),dp(11));
        button.setBackground(interactive(primary?accent:panel,primary?0:border,8));button.setBackgroundTintList(null);
        LinearLayout.LayoutParams p=new LinearLayout.LayoutParams(-1,-2);p.topMargin=dp(10);
        button.setOnClickListener(click(action));content.addView(button,p);
    }
    private void addToolbarAction(int action,String title) {
        Button button=new Button(this);button.setAllCaps(false);button.setText("");button.setContentDescription(title);
        button.setMinHeight(dp(48));button.setMinimumHeight(dp(48));button.setPadding(dp(10),dp(10),dp(10),dp(10));
        button.setGravity(Gravity.CENTER);button.setBackground(interactive(panel,border,8));button.setBackgroundTintList(null);
        button.setCompoundDrawablesWithIntrinsicBounds(new RescueIcon(title,foreground,23),null,null,null);
        button.setOnClickListener(click(action));
        toolbar.addView(button,new LinearLayout.LayoutParams(dp(48),dp(48)));
    }

    private int[] statusColors() {
        return dark?new int[]{0xff8996a6,0xff89bff6,0xffffc281,0xffa4e5bb,0xffee958f,0xffb8a4e1}
            :new int[]{0xff65727c,0xff2e65ad,0xff9a5916,0xff28754b,0xffaa4941,0xff7055a4};
    }
    private void addWorkload(String csv) {
        metricRow=null;metricCount=0;
        String[] raw=csv.split(",");
        if(raw.length!=6)return;
        int[] counts=new int[6];int total=0;
        try{for(int i=0;i<6;i++){counts[i]=Integer.parseInt(raw[i]);if(counts[i]<0||counts[i]>4096)return;total+=counts[i];}}
        catch(NumberFormatException invalid){return;}
        String[] names={"Pending","Running","Interrupted","Completed","Failed","Cancelled"};int[] colors=statusColors();
        LinearLayout card=vertical();card.setPadding(dp(16),dp(16),dp(16),dp(16));card.setBackground(surface(panel,border,12));
        card.addView(label("WORKLOAD",12,secondary,true),new LinearLayout.LayoutParams(-1,-2));space(card,8);
        TextView number=label(Integer.toString(total),40,foreground,true);number.setTypeface(Typeface.create("monospace",Typeface.NORMAL));card.addView(number);
        card.addView(label(total==1?"recorded task":"recorded tasks",14,secondary,false));
        space(card,16);
        LinearLayout bar=new LinearLayout(this);bar.setBackground(surface(mutedPanel,0,6));bar.setClipToOutline(true);
        if(total>0){for(int i=0;i<6;i++){if(counts[i]>0){View segment=new View(this);segment.setBackgroundColor(colors[i]);bar.addView(segment,new LinearLayout.LayoutParams(0,-1,counts[i]));}}}
        bar.setImportantForAccessibility(View.IMPORTANT_FOR_ACCESSIBILITY_NO);card.addView(bar,new LinearLayout.LayoutParams(-1,dp(10)));
        space(card,12);
        LinearLayout pair=null;int columns=getResources().getConfiguration().fontScale>1.4f?1:2;
        for(int i=0;i<6;i++){
            if(i%columns==0){pair=new LinearLayout(this);pair.setPadding(0,dp(4),0,dp(4));card.addView(pair,new LinearLayout.LayoutParams(-1,-2));}
            LinearLayout cell=new LinearLayout(this);cell.setGravity(Gravity.CENTER_VERTICAL);
            View dot=new View(this);dot.setBackground(surface(colors[i],0,3));dot.setImportantForAccessibility(View.IMPORTANT_FOR_ACCESSIBILITY_NO);
            cell.addView(dot,new LinearLayout.LayoutParams(dp(8),dp(8)));
            TextView legend=label(names[i]+" "+counts[i],13,foreground,false);legend.setPadding(dp(7),0,dp(6),0);
            cell.addView(legend,new LinearLayout.LayoutParams(0,-2,1));
            pair.addView(cell,new LinearLayout.LayoutParams(0,-2,1));
        }
        LinearLayout.LayoutParams params=new LinearLayout.LayoutParams(-1,-2);params.topMargin=dp(6);
        content.addView(card,params);space(content,4);
    }

    private void addEvent(String title,String detail,String sequence){
        metricRow=null;metricCount=0;
        LinearLayout row=new LinearLayout(this);row.setGravity(Gravity.CENTER_VERTICAL);row.setPadding(0,dp(12),0,dp(12));
        android.widget.ImageView icon=new android.widget.ImageView(this);icon.setImageDrawable(new RescueIcon("event",accent,20));
        icon.setImportantForAccessibility(View.IMPORTANT_FOR_ACCESSIBILITY_NO);row.addView(icon,new LinearLayout.LayoutParams(dp(28),dp(28)));
        LinearLayout body=vertical();body.setPadding(dp(8),0,dp(8),0);body.addView(label(title,15,foreground,true));body.addView(label(detail,13,secondary,false));
        row.addView(body,new LinearLayout.LayoutParams(0,-2,1));
        TextView number=label(sequence,12,secondary,false);number.setTypeface(Typeface.create("monospace",Typeface.NORMAL));row.addView(number);
        content.addView(row,new LinearLayout.LayoutParams(-1,-2));divider(content);
    }

    /** Original one-weight vector icon family. Standard button owns semantics. */
    private final class RescueIcon extends Drawable {
        private final String name;private final int color,size;
        private final Paint p=new Paint(Paint.ANTI_ALIAS_FLAG);
        RescueIcon(String n,int c,int d){name=n;color=c;size=dp(d);}
        @Override public int getIntrinsicWidth(){return size;}
        @Override public int getIntrinsicHeight(){return size;}
        @Override public void setAlpha(int alpha){p.setAlpha(alpha);}
        @Override public void setColorFilter(ColorFilter f){p.setColorFilter(f);}
        @Override public int getOpacity(){return PixelFormat.TRANSLUCENT;}
        private void line(Canvas c,float a,float b,float x,float y){c.drawLine(a,b,x,y,p);}
        @Override public void draw(Canvas c){
            int save=c.save();c.translate(getBounds().left,getBounds().top);c.scale(getBounds().width()/24f,getBounds().height()/24f);
            p.setColor(color);p.setStyle(Paint.Style.STROKE);p.setStrokeWidth(1.65f);p.setStrokeCap(Paint.Cap.ROUND);p.setStrokeJoin(Paint.Join.ROUND);
            switch(name){
                case "brand":
                    c.drawRoundRect(new RectF(2,2,22,22),5,5,p);
                    c.drawCircle(7.5f,12,2.2f,p);c.drawCircle(16.5f,7.5f,2.2f,p);c.drawCircle(16.5f,16.5f,2.2f,p);
                    line(c,9.4f,10.8f,14.5f,8.6f);line(c,9.4f,13.2f,14.5f,15.4f);break;
                case "Overview":
                    c.drawRoundRect(new RectF(3,3,10,10),1,1,p);c.drawRoundRect(new RectF(14,3,21,10),1,1,p);
                    c.drawRoundRect(new RectF(3,14,10,21),1,1,p);c.drawRoundRect(new RectF(14,14,21,21),1,1,p);break;
                case "Tasks":
                    c.drawRoundRect(new RectF(4,3,20,21),2,2,p);line(c,8,8,10,10);line(c,10,10,14,6);line(c,8,15,16,15);break;
                case "Agents":
                    c.drawCircle(12,6.5f,3,p);c.drawRoundRect(new RectF(5,12,19,21),3,3,p);line(c,2,9,5,9);line(c,19,9,22,9);break;
                case "Projects":
                    Path folder=new Path();folder.moveTo(3,6);folder.lineTo(10,6);folder.lineTo(13,9);folder.lineTo(21,9);folder.lineTo(21,20);folder.lineTo(3,20);folder.close();c.drawPath(folder,p);break;
                case "Settings":
                    line(c,4,6,20,6);line(c,4,12,20,12);line(c,4,18,20,18);
                    p.setStyle(Paint.Style.FILL);p.setColor(panel);c.drawCircle(9,6,3,p);c.drawCircle(16,12,3,p);c.drawCircle(12,18,3,p);
                    p.setStyle(Paint.Style.STROKE);p.setColor(color);c.drawCircle(9,6,3,p);c.drawCircle(16,12,3,p);c.drawCircle(12,18,3,p);break;
                case "chevron":line(c,9,6,15,12);line(c,15,12,9,18);break;
                default:c.drawCircle(12,12,6,p);c.drawCircle(12,12,1.5f,p);break;
            }
            c.restoreToCount(save);
        }
    }
    private void addNav(int action,String title,boolean selected) {
        nav.setVisibility(View.VISIBLE);
        Button item=new Button(this);item.setAllCaps(false);item.setText(title);item.setTextSize(13);
        item.setTextColor(selected?accent:secondary);item.setTypeface(Typeface.create("sans-serif-medium",Typeface.NORMAL));
        item.setMinHeight(dp(64));item.setMinimumHeight(dp(64));item.setPadding(dp(2),dp(8),dp(2),dp(8));
        item.setGravity(Gravity.CENTER);item.setBackground(interactive(selected?mutedPanel:panel,0,8));
        item.setCompoundDrawablesWithIntrinsicBounds(null,new RescueIcon(title,selected?accent:secondary,21),null,null);item.setCompoundDrawablePadding(dp(4));item.setBackgroundTintList(null);
        item.setSelected(selected);item.setOnClickListener(click(action));
        LinearLayout.LayoutParams p=new LinearLayout.LayoutParams(0,-2,1);p.leftMargin=dp(2);p.rightMargin=dp(2);nav.addView(item,p);
    }
}
