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
        // Renderer ABI admits precisely the two read purposes; no write or
        // branch metadata on a refs request, and SHA-1 must be exact/lowercase.
        ok(CredentialWorkerPolicy.Review.fromRenderer(1,1,"example","repo","","",1)!=null);
        ok(CredentialWorkerPolicy.Review.fromRenderer(1,1,"example","repo","main","a".repeat(40),2)!=null);
        ok(CredentialWorkerPolicy.Review.fromRenderer(1,1,"example","repo","main","",1)==null);
        ok(CredentialWorkerPolicy.Review.fromRenderer(1,1,"example","repo","","a".repeat(40),1)==null);
        ok(CredentialWorkerPolicy.Review.fromRenderer(1,1,"example","repo","","",2)==null);
        ok(CredentialWorkerPolicy.Review.fromRenderer(1,1,"example","repo","main","A".repeat(40),2)==null);
        for(int rejectedPurpose:new int[]{-1,0,3,4,99})
            ok(CredentialWorkerPolicy.Review.fromRenderer(1,1,"example","repo","main","a".repeat(40),rejectedPurpose)==null);
        ok(CredentialWorkerPolicy.Review.tree(1,1,"example","repo","feature/foo]bar","a".repeat(40))!=null);
        ok(CredentialWorkerPolicy.Review.tree(1,1,"example","repo","@","a".repeat(40))!=null);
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
        // Fresh refs -> exact tree review. Old refs credentials and review
        // cannot authorize a tree, differently scoped tree, or write purpose.
        CredentialWorkerPolicy sequence=new CredentialWorkerPolicy();
        CredentialWorkerPolicy.Review refs=CredentialWorkerPolicy.Review.fromRenderer(3,11,"Owner","repo","","",1);
        ok(refs.wirePurpose()==1&&sequence.begin(refs));
        CredentialWorkerPolicy.Task refTask=sequence.submit(refs,USER,TOKEN);
        refTask.run((r,u,t)->{
            captured[0]=u;captured[1]=t;
            return r.wirePurpose()==1&&r.branch.isEmpty()&&r.reviewedOid.isEmpty();
        });
        byte[] oldUser=captured[0],oldToken=captured[1];
        ok(sequence.complete(refTask,3,11)==1&&zero(oldUser)&&zero(oldToken));
        CredentialWorkerPolicy.Review exactTree=CredentialWorkerPolicy.Review.fromRenderer(3,12,"Owner",
                "repo","feature/fresh","0123456789abcdef0123456789abcdef01234567",2);
        ok(!sequence.begin(refs));
        ok(exactTree.wirePurpose()==2&&sequence.begin(exactTree));
        ok(sequence.submit(refs,USER,TOKEN)==null);
        ok(sequence.submit(CredentialWorkerPolicy.Review.tree(3,12,"Owner","repo","feature/other",
                exactTree.reviewedOid),USER,TOKEN)==null);
        ok(sequence.submit(CredentialWorkerPolicy.Review.tree(3,12,"Owner","repo","feature/fresh",
                "a".repeat(40)),USER,TOKEN)==null);
        ok(sequence.submit(CredentialWorkerPolicy.Review.tree(3,12,"Other","repo","feature/fresh",
                exactTree.reviewedOid),USER,TOKEN)==null);
        ok(sequence.complete(refTask,3,11)==0&&sequence.busy());
        CredentialWorkerPolicy.Task treeTask=sequence.submit(exactTree,new StringBuilder("fresh-user"),
                new StringBuilder("different_test_only"));
        ok(treeTask!=null);
        treeTask.run((r,u,t)->{
            captured[0]=u;captured[1]=t;
            return r==exactTree&&r.wirePurpose()==2&&r.owner.equals("Owner")&&r.repo.equals("repo")
                    &&r.branch.equals("feature/fresh")&&r.reviewedOid.equals("0123456789abcdef0123456789abcdef01234567")
                    &&u!=oldUser&&t!=oldToken;
        });
        ok(zero(captured[0])&&zero(captured[1])&&zero(oldUser)&&zero(oldToken));
        // Once native worker returned, background/rotation before UI delivery
        // still discards the result; a fresh reviewed request is required.
        sequence.discard(exactTree);
        ok(sequence.complete(treeTask,3,12)==0&&!sequence.begin(exactTree));
        CredentialWorkerPolicy.Review freshTree=CredentialWorkerPolicy.Review.tree(3,13,"Owner","repo",
                exactTree.branch,exactTree.reviewedOid);
        ok(sequence.begin(freshTree));
        sequence.discard(refs);
        ok(sequence.busy());
        CredentialWorkerPolicy.Task freshTask=sequence.submit(freshTree,USER,TOKEN);
        freshTask.run((r,u,t)->r.wirePurpose()==2);
        ok(sequence.complete(freshTask,3,13)==1);
        // Note reads are a dedicated exact-source route, never purpose 3 on the old ABI.
        String oid="a".repeat(40),blob="b".repeat(40),path="Plans/Unicode é.md";
        CredentialWorkerPolicy.Review note=CredentialWorkerPolicy.Review.note(3,14,"Owner","repo","main",oid,path,blob);
        ok(note!=null&&note.purpose==CredentialWorkerPolicy.Purpose.NOTE_READ&&note.path.equals(path)&&note.blobId.equals(blob));
        try {note.wirePurpose();throw new AssertionError("note on legacy purpose ABI");}
        catch(IllegalStateException expected){checked++;}
        for(String badPath:new String[]{null,"","/a.md","a//b.md","../a.md",".hidden/a.md","a.md/"," a.md","a.md ","a.MD","x:"+path,"a\\b.md","a\n.md","a\u202e.md","a\ud800.md","é".repeat(127)+".md"})
            ok(CredentialWorkerPolicy.Review.note(3,14,"Owner","repo","main",oid,badPath,blob)==null);
        for(String badBlob:new String[]{null,"","B".repeat(40),"0".repeat(40),"b".repeat(39),"b".repeat(41)})
            ok(CredentialWorkerPolicy.Review.note(3,14,"Owner","repo","main",oid,path,badBlob)==null);
        ok(CredentialWorkerPolicy.Review.note(3,14,"Owner","repo","main","0".repeat(40),path,blob)==null);
        ok(CredentialWorkerPolicy.Review.note(3,14,"Owner","repo","main",oid,"x".repeat(253)+".md",blob)!=null);
        ok(sequence.begin(note));
        ok(sequence.submit(freshTree,USER,TOKEN)==null);
        ok(sequence.submit(CredentialWorkerPolicy.Review.note(3,14,"Owner","repo","main",oid,"Other.md",blob),USER,TOKEN)==null);
        ok(sequence.submit(CredentialWorkerPolicy.Review.note(3,14,"Owner","repo","main",oid,path,oid),USER,TOKEN)==null);
        CredentialWorkerPolicy.Task noteTask=sequence.submit(note,USER,TOKEN);
        ok(noteTask!=null);
        noteTask.run((r,u,t)->{
            captured[0]=u;captured[1]=t;
            return r==note&&r.owner.equals("Owner")&&r.repo.equals("repo")&&r.branch.equals("main")
                    &&r.reviewedOid.equals(oid)&&r.path.equals(path)&&r.blobId.equals(blob);
        });
        ok(zero(captured[0])&&zero(captured[1]));
        sequence.discard(note);ok(sequence.complete(noteTask,3,14)==0&&!sequence.begin(note));
        CredentialWorkerPolicy.Review freshNote=CredentialWorkerPolicy.Review.note(3,15,"Owner","repo","main",oid,path,blob);
        ok(sequence.begin(freshNote));sequence.discard(note);ok(sequence.busy());
        CredentialWorkerPolicy.Task freshNoteTask=sequence.submit(freshNote,USER,TOKEN);
        freshNoteTask.run((r,u,t)->r==freshNote);
        ok(sequence.complete(freshNoteTask,3,15)==1);
        Method noteFields=activity.getDeclaredMethod("addNoteCredentialFields",long.class,String.class,String.class,
                String.class,String.class,String.class,String.class);
        ok(Modifier.isPrivate(noteFields.getModifiers())&&!Modifier.isNative(noteFields.getModifiers())
                &&noteFields.getReturnType()==void.class);
        Method noteAbi=activity.getDeclaredMethod("nativeFetchAuthenticatedGitNote",long.class,long.class,
                String.class,String.class,String.class,String.class,String.class,String.class,byte[].class,byte[].class);
        ok(Modifier.isPrivate(noteAbi.getModifiers())&&Modifier.isNative(noteAbi.getModifiers())
                &&noteAbi.getReturnType()==boolean.class);
        System.out.println("Credential worker policy: "+checked+" cases passed");
    }
}
