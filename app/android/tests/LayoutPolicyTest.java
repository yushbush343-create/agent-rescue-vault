package dev.agentrescue.mobile;
public class LayoutPolicyTest {
    public static void main(String[] args) {
        int checked=0;
        int[] widths={280,320,360,393,411,480,600,840,1024};
        float[] scales={1f,1.15f,1.3f,1.5f,2f};
        for(int w:widths) for(float s:scales){
            int gutter=LayoutPolicy.gutter(w);
            if(gutter<12||gutter>24)throw new AssertionError("gutter");
            int usable=w-2*gutter;
            int columns=LayoutPolicy.metricColumns(w,s);
            if(columns==2&&(usable<300||s>1.3f))throw new AssertionError("metric overflow");
            int legends=LayoutPolicy.legendColumns(w,s);
            if(legends==2&&(usable<320||s>1.25f))throw new AssertionError("legend overflow");
            int nav=LayoutPolicy.navColumns(w,s,4);
            if(nav!=2&&nav!=4)throw new AssertionError("nav columns");
            if(nav==4&&w/s<320)throw new AssertionError("nav squeeze");
            if(LayoutPolicy.navColumns(w,s,2)!=2)throw new AssertionError("two tabs");
            if(LayoutPolicy.rail(w,260,s)!=(w>=480))throw new AssertionError("short rail");
            if(LayoutPolicy.rail(w,340,s)!=(w>=480))throw new AssertionError("rail policy");
            checked++;
        }
        for(boolean a:new boolean[]{true,false}) for(boolean e:new boolean[]{true,false}) for(boolean same:new boolean[]{true,false}){
            if(LayoutPolicy.motionMs(a,e,same)!=(a&&e&&!same?180:0))throw new AssertionError("motion");
            checked++;
        }
        System.out.println("Layout policy: "+checked+" cases passed");
    }
}
