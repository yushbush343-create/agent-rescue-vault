package dev.agentrescue.mobile;
import java.util.concurrent.CountDownLatch;
import java.util.concurrent.atomic.AtomicInteger;
public class PublicTreeGateTest {
    private static int checked;
    private static void ok(boolean pass){if(!pass)throw new AssertionError("case "+checked);checked++;}
    public static void main(String[] args) throws InterruptedException {
        RescueActivity.PublicTreeGate gate=new RescueActivity.PublicTreeGate();
        ok(!gate.busy());
        Object a=gate.newAttempt();
        ok(gate.isLatest(a));
        ok(gate.claim(a) && gate.busy());
        ok(!gate.claim(a));
        ok(gate.complete(a) && !gate.busy());
        ok(!gate.complete(a));
        Object b=gate.newAttempt();
        ok(gate.claim(b));
        gate.discard();
        ok(gate.busy() && !gate.isLatest(b));
        Object c=gate.newAttempt();
        ok(gate.isLatest(c)&&!gate.claim(c));
        ok(!gate.complete(b)&&!gate.busy());
        ok(!gate.complete(b)&&gate.isLatest(c));
        gate.discard();
        ok(!gate.isLatest(c));
        Object d=gate.newAttempt();
        ok(gate.claim(d));
        ok(!gate.complete(b)&&gate.busy());
        ok(gate.complete(d)&&!gate.busy());
        new RescueActivity.PublicTreeGate().discard();
        String exact="a".repeat(512*1024);
        ok(RescueActivity.PublicTreeGate.checkedJson(exact).equals(exact));
        ok(RescueActivity.PublicTreeGate.checkedJson(exact+"a").isEmpty());
        String multibyte="界".repeat(174763);
        ok(multibyte.length()<512*1024 && RescueActivity.PublicTreeGate.checkedJson(multibyte).isEmpty());
        ok(RescueActivity.PublicTreeGate.checkedJson(null).isEmpty());
        ok(RescueActivity.PublicTreeGate.checkedJson("").isEmpty());
        RescueActivity.PublicTreeGate tree=new RescueActivity.PublicTreeGate();
        RescueActivity.PublicTreeGate note=new RescueActivity.PublicTreeGate();
        Object treeAttempt=tree.newAttempt();
        Object noteAttempt=note.newAttempt();
        Object remoteAttempt=new Object();
        ok(!RescueActivity.PublicTreeGate.networkBusy());
        ok(!RescueActivity.PublicTreeGate.reserveNetwork(null));
        ok(RescueActivity.PublicTreeGate.reserveNetwork(treeAttempt));
        ok(RescueActivity.PublicTreeGate.networkBusy());
        ok(!RescueActivity.PublicTreeGate.reserveNetwork(noteAttempt));
        ok(!RescueActivity.PublicTreeGate.releaseNetwork(noteAttempt));
        ok(tree.claim(treeAttempt));
        tree.discard();
        ok(!tree.isLatest(treeAttempt)&&RescueActivity.PublicTreeGate.networkBusy());
        ok(!note.claim(treeAttempt));
        ok(!RescueActivity.PublicTreeGate.reserveNetwork(remoteAttempt));
        ok(RescueActivity.PublicTreeGate.releaseNetwork(treeAttempt));
        ok(!tree.complete(treeAttempt));
        ok(RescueActivity.PublicTreeGate.reserveNetwork(noteAttempt));
        ok(note.claim(noteAttempt));
        ok(!RescueActivity.PublicTreeGate.releaseNetwork(treeAttempt)&&RescueActivity.PublicTreeGate.networkBusy());
        note.discard();
        Object retry=note.newAttempt();
        ok(!note.claim(retry)&&!RescueActivity.PublicTreeGate.reserveNetwork(retry));
        ok(RescueActivity.PublicTreeGate.releaseNetwork(noteAttempt));
        ok(!note.complete(noteAttempt));
        ok(RescueActivity.PublicTreeGate.reserveNetwork(retry));
        ok(note.claim(retry));
        ok(!RescueActivity.PublicTreeGate.releaseNetwork(noteAttempt));
        ok(RescueActivity.PublicTreeGate.releaseNetwork(retry));
        ok(note.complete(retry)&&!RescueActivity.PublicTreeGate.networkBusy());
        ok(!RescueActivity.PublicTreeGate.releaseNetwork(null));
        // Hold the winning reservation until every competing worker tried.
        CountDownLatch go=new CountDownLatch(1);
        CountDownLatch attempted=new CountDownLatch(8);
        AtomicInteger winners=new AtomicInteger();
        AtomicInteger releases=new AtomicInteger();
        Thread[] workers=new Thread[8];
        for(int i=0;i<workers.length;i++){
            workers[i]=new Thread(()->{
                Object worker=new Object();
                try {
                    go.await();
                    boolean won=RescueActivity.PublicTreeGate.reserveNetwork(worker);
                    if(won)winners.incrementAndGet();
                    attempted.countDown();
                    attempted.await();
                    if(won&&RescueActivity.PublicTreeGate.releaseNetwork(worker))releases.incrementAndGet();
                } catch(InterruptedException interrupted){
                    Thread.currentThread().interrupt();
                }
            });
            workers[i].start();
        }
        go.countDown();
        for(Thread worker:workers)worker.join();
        ok(winners.get()==1);
        ok(releases.get()==1&&!RescueActivity.PublicTreeGate.networkBusy());
        System.out.println("Public fetch policy: "+checked+" cases passed");
    }
}
