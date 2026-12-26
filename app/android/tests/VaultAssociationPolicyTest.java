package dev.agentrescue.mobile;

public final class VaultAssociationPolicyTest {
    private static int checked;
    private static void ok(boolean pass){if(!pass)throw new AssertionError("case "+checked);checked++;}
    public static void main(String[] args){
        VaultAssociationPolicy gate=new VaultAssociationPolicy();
        String target="owner/repository · main";
        ok(!gate.active());
        ok(!gate.begin(0,1,target,"0"));
        ok(!gate.begin(1,0,target,"0"));
        ok(!gate.begin(1,1,"bad\nlabel","0"));
        ok(!gate.begin(1,1,target,"01"));
        ok(gate.begin(1,1,target,"0"));
        ok(!gate.begin(1,2,target,"0"));
        ok(!gate.approve(1,1,target,"1","0",(i,r,t)->{throw new AssertionError();}));
        ok(!gate.selectedAnchor(1,2,"1",true,true));
        ok(!gate.selectedAnchor(1,1,"1",false,true));
        ok(!gate.selectedAnchor(1,1,"1",true,false));
        ok(gate.anchorCopyId()==null);
        ok(gate.selectedAnchor(1,1,"1",true,true));
        ok(gate.anchorCopyId().equals("1")&&gate.targetLabel().equals(target)&&gate.associationRevision().equals("0"));
        ok(!gate.selectedAnchor(1,1,"2",true,true));
        ok(!gate.approve(2,1,target,"1","0",(i,r,t)->{throw new AssertionError();}));
        ok(!gate.approve(1,2,target,"1","0",(i,r,t)->{throw new AssertionError();}));
        ok(!gate.approve(1,1,"different","1","0",(i,r,t)->{throw new AssertionError();}));
        ok(!gate.approve(1,1,target,"2","0",(i,r,t)->{throw new AssertionError();}));
        ok(!gate.approve(1,1,target,"1","1",(i,r,t)->{throw new AssertionError();}));
        ok(gate.approve(1,1,target,"1","0",(i,r,t)->i.equals("1")&&r.equals("0")&&t.equals(target)));
        ok(!gate.active()&&gate.anchorCopyId()==null&&gate.targetLabel()==null);
        ok(!gate.approve(1,1,target,"1","0",(i,r,t)->{throw new AssertionError();}));
        ok(!gate.begin(1,1,target,"0"));
        ok(!gate.begin(2,2,target,"0"));
        long next=2;
        for(String bad:new String[]{null,"","0","01","-1","18446744073709551616","a","1\n"}){
            long token=next++;
            ok(gate.begin(1,token,target,"0"));
            ok(!gate.selectedAnchor(1,token,bad,true,true));
            ok(gate.anchorCopyId()==null);
            gate.discard();
        }
        for(String bad:new String[]{null,""," leading","trailing ","Bad\nname","Vault\u202e","\ud800","a".repeat(257)})
            ok(!gate.begin(1,next,bad,"0"));
        long discarded=next++;
        ok(gate.begin(1,discarded,target,"18446744073709551615"));
        ok(gate.selectedAnchor(1,discarded,"18446744073709551615",true,true));
        gate.discard();
        ok(!gate.active()&&!gate.approve(1,discarded,target,"18446744073709551615","18446744073709551615",(i,r,t)->{throw new AssertionError();}));
        ok(!gate.begin(1,discarded,target,"0"));
        long rejected=next++;
        ok(gate.begin(1,rejected,target,"5"));
        ok(gate.selectedAnchor(1,rejected,"4",true,true));
        ok(!gate.approve(1,rejected,target,"4","5",(i,r,t)->false)&&!gate.active());
        long failed=next++;
        ok(gate.begin(1,failed,target,"6"));
        ok(gate.selectedAnchor(1,failed,"5",true,true));
        ok(!gate.approve(1,failed,target,"5","6",(i,r,t)->{throw new IllegalStateException("synthetic");})&&!gate.active());
        System.out.println("Vault association policy: "+checked+" cases passed");
    }
}
