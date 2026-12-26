package dev.agentrescue.mobile;

import java.lang.reflect.Field;
import java.lang.reflect.Method;
import java.lang.reflect.Modifier;
import java.util.concurrent.CountDownLatch;
import java.util.concurrent.atomic.AtomicInteger;

public final class CredentialWorkerPolicyTest {
    private static int checked;
    private static final String USER="example-user", TOKEN="dummy_test_only_123";
    private static void ok(boolean pass){if(!pass)throw new AssertionError("case "+checked);checked++;}
    private static boolean zero(byte[] bytes){
        for(byte b:bytes)if(b!=0)return false;
        return true;
    }
    private static CredentialWorkerPolicy.Review refs(long session,long request){
        return CredentialWorkerPolicy.Review.refs(session,request,"example","repo");
    }
    private static byte[] queued(CredentialWorkerPolicy.Task task,String field) throws Exception{
        Field f=task.getClass().getDeclaredField(field);f.setAccessible(true);
        return (byte[])f.get(task);
    }
    public static void main(String[] args) throws Exception{
        CredentialWorkerPolicy gate=new CredentialWorkerPolicy();
        ok(refs(0,1)==null);
        ok(refs(1,0)==null);
        ok(CredentialWorkerPolicy.Review.refs(1,1,"bad/url","repo")==null);
        ok(CredentialWorkerPolicy.Review.refs(1,1,"example","repo.git")==null);
        ok(CredentialWorkerPolicy.Review.tree(1,1,"example","repo","main","0".repeat(40))==null);
        ok(CredentialWorkerPolicy.Review.tree(1,1,"example","repo","main\n","a".repeat(40))==null);
        for(String tokenLabel:new String[]{"ghp_mock","GHO_mock","ghU_mock","GHS_mock","ghr_mock","GitHub_PAT_mock"}){
            ok(CredentialWorkerPolicy.Review.refs(1,1,tokenLabel,"repo")==null);
            ok(CredentialWorkerPolicy.Review.refs(1,1,"owner",tokenLabel)==null);
            ok(CredentialWorkerPolicy.Review.tree(1,1,"owner","repo","feature/"+tokenLabel,"a".repeat(40))==null);
        }
        ok(!CredentialWorkerPolicy.looksCredentialLikeTarget(null));
        ok(!CredentialWorkerPolicy.looksCredentialLikeTarget("owner/repo"));
        ok(CredentialWorkerPolicy.looksCredentialLikeTarget(" owner/GHP_mock "));
        ok(CredentialWorkerPolicy.looksCredentialLikeTarget("prefix github_PAT_mock"));
        CharSequence noStringTarget=new CharSequence(){
            private final String fake="owner/GHO_mock";
            public int length(){return fake.length();}
            public char charAt(int i){return fake.charAt(i);}
            public CharSequence subSequence(int a,int b){throw new AssertionError();}
            public String toString(){throw new AssertionError();}
        };
        ok(CredentialWorkerPolicy.looksCredentialLikeTarget(noStringTarget));
        CredentialWorkerPolicy.Review first=refs(1,1);
        ok(gate.begin(first));
        ok(!gate.begin(refs(1,2)));
        ok(gate.submit(refs(1,1),USER,TOKEN)==null);
        CredentialWorkerPolicy.Task one=gate.submit(first,new StringBuilder(USER),new StringBuilder(TOKEN));
        ok(one!=null&&gate.busy()&&CredentialWorkerPolicy.workerBusy());
        ok(gate.submit(first,USER,TOKEN)==null);
        CredentialWorkerPolicy outsider=new CredentialWorkerPolicy();
        CredentialWorkerPolicy.Review outside=refs(2,1);
        ok(outsider.begin(outside));
        ok(outsider.submit(outside,USER,TOKEN)==null);
        final byte[][] captured=new byte[2][];
        AtomicInteger ran=new AtomicInteger();
        one.run((review,user,token)->{
            captured[0]=user;captured[1]=token;ran.incrementAndGet();
            return review==first&&user.length==USER.length()&&token.length==TOKEN.length();
        });
        one.run((r,u,t)->{ran.incrementAndGet();return false;});
        ok(ran.get()==1&&zero(captured[0])&&zero(captured[1]));
        ok(!CredentialWorkerPolicy.workerBusy()&&gate.busy());
        ok(gate.complete(one,1,2)==0&&gate.busy());
        ok(gate.complete(one,1,1)==1&&!gate.busy());
        ok(gate.complete(one,1,1)==0&&!gate.begin(first));
        CredentialWorkerPolicy.Review invalid=refs(1,2);
        ok(gate.begin(invalid));
        ok(gate.submit(invalid,USER,"bad token")==null&&!gate.busy());
        CredentialWorkerPolicy.Review failed=refs(1,3);
        ok(gate.begin(failed));
        CredentialWorkerPolicy.Task two=gate.submit(failed,USER,TOKEN);
        two.run((r,u,t)->{captured[0]=u;captured[1]=t;throw new IllegalStateException("synthetic");});
        ok(zero(captured[0])&&zero(captured[1])&&gate.complete(two,1,3)==2);
        CredentialWorkerPolicy.Review canceled=refs(1,4);
        ok(gate.begin(canceled));
        CredentialWorkerPolicy.Task queued=gate.submit(canceled,USER,TOKEN);
        byte[] queuedUser=queued(queued,"username"),queuedToken=queued(queued,"token");
        gate.discard();
        ok(zero(queuedUser)&&zero(queuedToken)&&!gate.busy()&&!CredentialWorkerPolicy.workerBusy());
        queued.run((r,u,t)->{throw new AssertionError("canceled worker ran");});
        ok(gate.complete(queued,1,4)==0&&!gate.begin(canceled));
        CredentialWorkerPolicy.Review tree=CredentialWorkerPolicy.Review.tree(1,5,"example","repo","main","a".repeat(40));
        ok(tree!=null&&gate.begin(tree));
        CredentialWorkerPolicy.Task running=gate.submit(tree,USER,TOKEN);
        CountDownLatch entered=new CountDownLatch(1),finish=new CountDownLatch(1);
        Thread worker=new Thread(()->running.run((r,u,t)->{
            captured[0]=u;captured[1]=t;entered.countDown();
            try{finish.await();}catch(InterruptedException ignored){Thread.currentThread().interrupt();return false;}
            return true;
        }));
        worker.start();entered.await();
        gate.discard(); // represents pause, rotation, back or explicit cancel
        ok(gate.busy()&&CredentialWorkerPolicy.workerBusy());
        ok(!gate.begin(refs(1,6)));
        finish.countDown();worker.join();
        ok(zero(captured[0])&&zero(captured[1])&&!CredentialWorkerPolicy.workerBusy());
        ok(gate.complete(running,1,5)==0&&!gate.busy());
        CredentialWorkerPolicy.Review fresh=refs(1,6);
        ok(gate.begin(fresh));
        gate.discard(tree);
        ok(gate.busy());
        CredentialWorkerPolicy.Task next=gate.submit(fresh,USER,TOKEN);
        ok(gate.complete(running,1,5)==0&&gate.busy());
        next.run((r,u,t)->false);
        ok(gate.complete(next,1,6)==2);
        CredentialWorkerPolicy.Review paused=refs(1,7);
        ok(gate.begin(paused));gate.discard();
        ok(gate.submit(paused,USER,TOKEN)==null&&!gate.begin(paused));
        CredentialWorkerPolicy.Review tooLong=refs(1,8);
        ok(gate.begin(tooLong));
        ok(gate.submit(tooLong,"a".repeat(40),TOKEN)==null&&!gate.busy());
        CredentialWorkerPolicy.Review exact=refs(1,9);
        ok(gate.begin(exact));
        CredentialWorkerPolicy.Task max=gate.submit(exact,"a".repeat(39),"b".repeat(512));
        ok(max!=null);
        max.run((r,u,t)->{captured[0]=u;captured[1]=t;return u.length==39&&t.length==512;});
        ok(gate.complete(max,1,9)==1&&zero(captured[0])&&zero(captured[1]));
        // ABI verification loads but never initializes the Activity or JNI library.
        Class<?> activity=Class.forName("dev.agentrescue.mobile.RescueActivity",false,
                CredentialWorkerPolicyTest.class.getClassLoader());
        Method fields=activity.getDeclaredMethod("addCredentialFields",long.class,String.class,String.class,
                String.class,String.class,int.class);
        ok(Modifier.isPrivate(fields.getModifiers())&&!Modifier.isNative(fields.getModifiers())
                &&fields.getReturnType()==void.class);
        Method workerAbi=activity.getDeclaredMethod("nativeFetchAuthenticatedGit",long.class,long.class,
                String.class,String.class,String.class,String.class,int.class,byte[].class,byte[].class);
        ok(Modifier.isPrivate(workerAbi.getModifiers())&&Modifier.isNative(workerAbi.getModifiers())
                &&workerAbi.getReturnType()==boolean.class);
        Method callback=activity.getDeclaredMethod("nativeAuthenticatedGitResult",long.class,long.class,int.class);
        ok(Modifier.isPrivate(callback.getModifiers())&&Modifier.isNative(callback.getModifiers())
                &&callback.getReturnType()==void.class);
        Method discard=activity.getDeclaredMethod("discardAuthenticatedGit");
        ok(Modifier.isPrivate(discard.getModifiers())&&discard.getReturnType()==void.class);
        Method lifecycle=activity.getDeclaredMethod("nativeDiscardAuthenticatedGitState",long.class);
        ok(Modifier.isPrivate(lifecycle.getModifiers())&&Modifier.isNative(lifecycle.getModifiers())
                &&lifecycle.getReturnType()==void.class);
        Class<?> buildConfig=Class.forName("dev.agentrescue.mobile.AuthGitBuildConfig",false,
                CredentialWorkerPolicyTest.class.getClassLoader());
        Field enabled=buildConfig.getDeclaredField("ENABLED");enabled.setAccessible(true);
        ok(enabled.getBoolean(null)==Boolean.parseBoolean(System.getProperty("agentrescue.auth.expected","false")));
        // Compose the exact shared-network reservation token with credential
        // cancellation: a canceled queued task cannot release a new operation.
        CredentialWorkerPolicy.Review reserved=refs(1,10);
        ok(RescueActivity.PublicTreeGate.reserveNetwork(reserved)&&gate.begin(reserved));
        CredentialWorkerPolicy.Task reservedTask=gate.submit(reserved,USER,TOKEN);
        ok(reservedTask!=null);
        gate.discard(reserved);
        ok(!gate.busy()&&RescueActivity.PublicTreeGate.releaseNetwork(reserved));
        Object later=new Object();
        ok(RescueActivity.PublicTreeGate.reserveNetwork(later));
        reservedTask.run((r,u,t)->{throw new AssertionError("discarded task ran");});
        ok(!RescueActivity.PublicTreeGate.releaseNetwork(reserved)
                &&RescueActivity.PublicTreeGate.networkBusy());
        ok(RescueActivity.PublicTreeGate.releaseNetwork(later));
        System.out.println("Credential worker policy: "+checked+" cases passed");
    }
}
