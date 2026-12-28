package dev.agentrescue.mobile;

public final class PrivateDraftInputPolicyTest {
    private static int checked;
    private static void ok(boolean pass){if(!pass)throw new AssertionError("case "+checked);checked++;}
    private static boolean accepts(String destination,int ds,int de,String source,int cap){
        return PrivateDraftInputPolicy.fitsReplacement(destination,ds,de,source,0,source.length(),cap);
    }
    public static void main(String[] args){
        for(String screen:new String[]{"Record local chat entry","Record task message"}){
            ok(PrivateDraftInputPolicy.byteCap(screen,"Message")==2048);
            ok(PrivateDraftInputPolicy.byteCap(screen,"Token")==0);
            ok(PrivateDraftInputPolicy.byteCap(screen,"Commit message")==0);
            ok(accepts("",0,0,"😀".repeat(512),2048));
            ok(!accepts("",0,0,"😀".repeat(513),2048));
            ok(accepts("",0,0,"é".repeat(1024),2048));
            ok(!accepts("",0,0,"é".repeat(1025),2048));
        }
        ok(PrivateDraftInputPolicy.byteCap("Agent chat","Message")==0);
        ok(PrivateDraftInputPolicy.byteCap("Shared task channel","Message")==0);
        ok(PrivateDraftInputPolicy.byteCap("Import bridge observation","Observation metadata")==2048);
        ok(PrivateDraftInputPolicy.byteCap("Import bridge observation","Token")==0);
        ok(PrivateDraftInputPolicy.byteCap("Review bridge observation","Observation metadata")==0);
        ok(PrivateDraftInputPolicy.byteCap("External coordination","Observation metadata")==0);
        ok(accepts("",0,0,"😀".repeat(512),2048));
        ok(!accepts("",0,0,"😀".repeat(513),2048));
        String screen="Replacement commit details";
        ok(PrivateDraftInputPolicy.byteCap(screen,"Author name")==128);
        ok(PrivateDraftInputPolicy.byteCap(screen,"Author email")==254);
        ok(PrivateDraftInputPolicy.byteCap(screen,"Commit Unix seconds")==12);
        ok(PrivateDraftInputPolicy.byteCap(screen,"Commit timezone (+HHMM or -HHMM)")==5);
        ok(PrivateDraftInputPolicy.byteCap(screen,"Commit message")==512);
        ok(PrivateDraftInputPolicy.byteCap("New task","Author name")==0);
        ok(PrivateDraftInputPolicy.byteCap(screen,"unknown")==0);
        ok(accepts("",0,0,"a".repeat(128),128));
        ok(!accepts("",0,0,"a".repeat(129),128));
        ok(accepts("",0,0,"é".repeat(64),128));
        ok(!accepts("",0,0,"é".repeat(65),128));
        ok(accepts("",0,0,"😀".repeat(32),128));
        ok(!accepts("",0,0,"😀".repeat(33),128));
        ok(accepts("",0,0,"a".repeat(511)+"\n",512));
        ok(!accepts("",0,0,"a".repeat(512)+"\n",512));
        ok(accepts("a".repeat(128),0,2,"é",128));
        ok(!accepts("a".repeat(128),0,1,"é",128));
        ok(accepts("abcdef",1,5,"",2));
        ok(accepts("😀",0,2,"a",1));
        ok(!accepts("😀",0,1,"",3)); // malformed remaining surrogate
        ok(accepts("",0,0,"",128)); // deletion/empty during edit allowed
        ok(accepts("abc",1,2,"\t",3)); // shape remains Rust's job
        ok(accepts("abc",1,2,"\n",3));
        ok(!accepts("abc",2,1,"x",3));
        ok(!accepts("abc",-1,1,"x",3));
        ok(!accepts("abc",1,4,"x",3));
        ok(!PrivateDraftInputPolicy.fitsReplacement("abc",1,2,"x",0,2,3));
        ok(!PrivateDraftInputPolicy.fitsReplacement(null,0,0,"x",0,1,3));
        ok(PrivateDraftInputPolicy.fitsReplacement("a",1,1,"abc",1,2,2));
        CharSequence noString=new CharSequence(){
            public int length(){return 2;}
            public char charAt(int i){return i==0?'é':'x';}
            public CharSequence subSequence(int a,int b){throw new AssertionError();}
            public String toString(){throw new AssertionError();}
        };
        ok(PrivateDraftInputPolicy.fitsReplacement("",0,0,noString,0,2,3));
        ok(!PrivateDraftInputPolicy.fitsReplacement("",0,0,noString,0,2,2));
        ok(!accepts("",0,0,"\ud800",4));
        ok(!accepts("",0,0,"\udc00",4));
        ok(PrivateDraftInputPolicy.fitsReplacement("\ud800",1,1,"\udc00",0,1,4));
        ok(!PrivateDraftInputPolicy.fitsReplacement("\ud800",1,1,"\udc00",0,1,3));
        ok(!PrivateDraftInputPolicy.looksCredentialLikeMetadata(null));
        ok(!PrivateDraftInputPolicy.looksCredentialLikeMetadata("Refactor task-board"));
        ok(!PrivateDraftInputPolicy.looksCredentialLikeMetadata("normal author name"));
        ok(PrivateDraftInputPolicy.looksCredentialLikeMetadata("metadata ghp_mock"));
        ok(PrivateDraftInputPolicy.looksCredentialLikeMetadata("metadata SK-test-only"));
        ok(PrivateDraftInputPolicy.looksCredentialLikeMetadata("metadata XOXB-test-only"));
        ok(PrivateDraftInputPolicy.looksCredentialLikeMetadata("(xoxp-test-only)"));
        ok(!PrivateDraftInputPolicy.looksCredentialLikeMetadata(noString));
        String provider="Register disconnected provider agent";
        ok(PrivateDraftInputPolicy.byteCap(provider,"Agent display name")==128);
        ok(PrivateDraftInputPolicy.byteCap(provider,"API key")==0);
        ok(PrivateDraftInputPolicy.byteCap(provider,"Token")==0);
        ok(PrivateDraftInputPolicy.byteCap("Provider readiness","Agent display name")==0);
        ok(PrivateDraftInputPolicy.byteCap("Agents","Agent display name")==0);
        ok(PrivateDraftInputPolicy.looksCredentialLikeProviderName("Agent Aiza"));
        ok(!PrivateDraftInputPolicy.looksCredentialLikeProviderName("OpenAI planner"));
        ok(PrivateDraftInputPolicy.looksCredentialLikeProviderName("Bearer team"));
        for(String fake:new String[]{"sk-test-only","SK-ANT-dummy","sk-or-test-only","ghp_dummy",
                "Agent AIza"+"x".repeat(30),"Bearer dummy_only_123","api_key=dummy_only_123"}){
            ok(PrivateDraftInputPolicy.looksCredentialLikeProviderName(fake));
            ok(!PrivateDraftInputPolicy.fitsProviderNameReplacement("",0,0,fake,0,fake.length(),128));
        }
        ok(PrivateDraftInputPolicy.fitsProviderNameReplacement("",0,0,"é".repeat(64),0,64,128));
        ok(!PrivateDraftInputPolicy.fitsProviderNameReplacement("",0,0,"é".repeat(65),0,65,128));
        ok(!PrivateDraftInputPolicy.fitsProviderNameReplacement("sk",2,2,"-test-only",0,10,128));
        ok(!PrivateDraftInputPolicy.fitsProviderNameReplacement("AIza",4,4,"x".repeat(30),0,30,128));
        ok(PrivateDraftInputPolicy.fitsProviderNameReplacement("sk-test-only",0,12,"Planner",0,7,128));
        ok(PrivateDraftInputPolicy.fitsProviderNameReplacement("",0,0,noString,0,2,128));
        ok(!PrivateDraftInputPolicy.fitsProviderNameReplacement("",0,0,"x",0,1,0));
        String profile="Register disconnected provider profile";
        ok(PrivateDraftInputPolicy.byteCap(profile,"Profile label")==64);
        ok(PrivateDraftInputPolicy.byteCap(profile,"Agent display name")==0);
        ok(PrivateDraftInputPolicy.byteCap(profile,"Token")==0);
        ok(PrivateDraftInputPolicy.byteCap(provider,"Profile label")==0);
        ok(PrivateDraftInputPolicy.byteCap("Review provider profile removal","Profile label")==0);
        String maxLabel="a".repeat(24)+"-"+ "b".repeat(24)+"_"+ "c".repeat(14);
        ok(PrivateDraftInputPolicy.fitsProviderProfileLabelReplacement("",0,0,maxLabel,0,64,64));
        ok(!PrivateDraftInputPolicy.fitsProviderProfileLabelReplacement("",0,0,maxLabel+"c",0,65,64));
        ok(!PrivateDraftInputPolicy.fitsProviderProfileLabelReplacement("",0,0,"a".repeat(25),0,25,64));
        ok(PrivateDraftInputPolicy.looksCredentialLikeProviderProfileLabel("Dev "+"x".repeat(25)));
        ok(!PrivateDraftInputPolicy.looksCredentialLikeProviderProfileLabel(maxLabel));
        for(String fake:new String[]{"sk_dummy","glpat-dummy","eyj_dummy","bearer","apikey","token-dummy","secret-dummy"})
            ok(PrivateDraftInputPolicy.looksCredentialLikeProviderProfileLabel(fake));
        ok(!PrivateDraftInputPolicy.fitsProviderProfileLabelReplacement("",0,0,"é",0,1,64));
        ok(!PrivateDraftInputPolicy.fitsProviderProfileLabelReplacement("",0,0,"A\nB",0,3,64));
        ok(!PrivateDraftInputPolicy.fitsProviderProfileLabelReplacement("",0,0,"A\u202eB",0,3,64));
        ok(!PrivateDraftInputPolicy.fitsProviderProfileLabelReplacement("",0,0,"A:B",0,3,64));
        ok(!PrivateDraftInputPolicy.fitsProviderProfileLabelReplacement("",0,0,"https://example",0,15,64));
        ok(!PrivateDraftInputPolicy.fitsProviderProfileLabelReplacement("sk",2,2,"-test-only",0,10,64));
        ok(!PrivateDraftInputPolicy.fitsProviderProfileLabelReplacement("",0,0,"AIza"+"x".repeat(30),0,34,64));
        ok(PrivateDraftInputPolicy.fitsProviderProfileLabelReplacement("",0,0,"Dev profile_1",0,13,64));
        ok(PrivateDraftInputPolicy.fitsProviderProfileLabelReplacement("Dev",0,3,"",0,0,64));
        // New registrations use identical conservative prefix boundaries and
        // long-ASCII-run guards across profile labels and Unicode agent names.
        for(String fake:new String[]{"Agent-sk_dummy","Planner_GHS_dummy","José-xapp-dummy",
                "Dev-XOXA-dummy","Dev_XOXR-dummy","Dev-xoxs-dummy","Agent-password_dummy",
                "Demo_token_dummy","Demo-secret_dummy","Demo-APIKEY","Example-glpat-dummy",
                "Demo-GHR_dummy","Demo-EYJdummy","Name@host","Local://fixture","x".repeat(25),
                "Agent_"+"x".repeat(25),"Name-éghu_dummy"}){
            ok(PrivateDraftInputPolicy.looksCredentialLikeProviderName(fake));
            ok(PrivateDraftInputPolicy.looksCredentialLikeProviderProfileLabel(fake));
            ok(!PrivateDraftInputPolicy.fitsProviderNameReplacement("",0,0,fake,0,fake.length(),128));
        }
        ok(!PrivateDraftInputPolicy.looksCredentialLikeProviderName("task-board"));
        ok(!PrivateDraftInputPolicy.looksCredentialLikeProviderName("Mask designer"));
        ok(!PrivateDraftInputPolicy.looksCredentialLikeProviderName("a".repeat(24)+"-"+"b".repeat(24)));
        ok(PrivateDraftInputPolicy.fitsProviderNameReplacement("",0,0,"Jose\u0301",0,5,128));
        ok(PrivateDraftInputPolicy.fitsProviderNameReplacement("",0,0,"日本語 Agent",0,9,128));
        ok(!PrivateDraftInputPolicy.fitsProviderNameReplacement("",0,0,"Agent\u202e",0,6,128));
        ok(!PrivateDraftInputPolicy.fitsProviderNameReplacement("",0,0,"Agent@example",0,13,128));
        ok(!PrivateDraftInputPolicy.fitsProviderProfileLabelReplacement("Demo-",5,5,"xapp-dummy",0,10,64));
        ok(!PrivateDraftInputPolicy.fitsProviderNameReplacement("Dev_",4,4,"password_dummy",0,14,128));
        System.out.println("Private draft input policy: "+checked+" cases passed");
    }
}
