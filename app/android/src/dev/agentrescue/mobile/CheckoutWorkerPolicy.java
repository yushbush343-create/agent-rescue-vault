package dev.agentrescue.mobile;

import java.util.concurrent.atomic.AtomicReference;

/**
 * Main-thread review ownership and one process-wide checkout reservation.
 * This policy performs no checkout, IO, JNI, destination selection or write.
 * Future callers must separately enforce Rust's reviewed-plan validation,
 * publication constraints and the shared storage/network exclusion gate.
 */
final class CheckoutWorkerPolicy {
    enum CancelResult {
        NOT_CURRENT,
        BEFORE_DISPATCH,
        // Work may have happened; cancellation only suppresses result delivery.
        AFTER_DISPATCH
    }
    private enum Stage { RESERVED, DISPATCHED, FINISHED, CANCELED_BEFORE_DISPATCH }

    static final class Ticket {
        final long session,request,generation;
        private Stage stage=Stage.RESERVED;
        private boolean discarded,nativeClaimed;
        private Ticket(long session,long request,long generation){
            this.session=session;this.request=request;this.generation=generation;
        }
        private boolean matches(long session,long request,long generation){
            return this.session==session&&this.request==request&&this.generation==generation;
        }
    }

    private static final AtomicReference<Ticket> worker=new AtomicReference<>();
    private long ownerSession,lastRequest,lastGeneration;
    // Only Activity main thread owns this local reference.
    private Ticket active;
    private boolean destroyed;

    static boolean workerBusy(){return worker.get()!=null;}
    boolean busy(){return active!=null;}

    /** Reserve only for a foreground, explicitly reviewed, monotone attempt. */
    Ticket begin(long session,long request,long generation,boolean foreground){
        if(destroyed||!foreground||session<=0||request<=0||generation<=0||busy()
                ||(ownerSession!=0&&session!=ownerSession)||request<=lastRequest||generation<lastGeneration)
            return null;
        Ticket ticket=new Ticket(session,request,generation);
        if(!worker.compareAndSet(null,ticket))return null;
        ownerSession=session;lastRequest=request;lastGeneration=generation;active=ticket;
        return ticket;
    }

    /**
     * The explicit dispatch boundary must occur before any checkout worker can
     * perform work. Failed thread scheduling after this transition must settle
     * through finish; it must not be reported as a proven pre-dispatch cancel.
     */
    boolean dispatch(Ticket ticket,long session,long request,long generation,boolean foreground){
        if(!foreground||destroyed||ticket==null||ticket!=active||!ticket.matches(session,request,generation))
            return false;
        synchronized(ticket){
            if(ticket.stage!=Stage.RESERVED||worker.get()!=ticket)return false;
            ticket.stage=Stage.DISPATCHED;
            return true;
        }
    }

    /** Main-thread cancellation, navigation or lifecycle invalidation. */
    CancelResult cancel(Ticket ticket){
        if(ticket==null||ticket!=active)return CancelResult.NOT_CURRENT;
        active=null;
        synchronized(ticket){
            ticket.discarded=true;
            if(ticket.stage==Stage.RESERVED){
                ticket.stage=Stage.CANCELED_BEFORE_DISPATCH;
                worker.compareAndSet(ticket,null);
                return CancelResult.BEFORE_DISPATCH;
            }
            // Never free a dispatched worker early. Even if it finished before
            // this cancel, the caller must not claim that no write occurred.
            return CancelResult.AFTER_DISPATCH;
        }
    }

    /**
     * Worker-side final claim immediately before native execution. Cancellation
     * that wins this lock suppresses the call; a claimed call may proceed and
     * its actual outcome remains unknown until Rust settles it.
     */
    static boolean claimNativeRun(Ticket ticket){
        if(ticket==null)return false;
        synchronized(ticket){
            if(ticket.stage!=Stage.DISPATCHED||worker.get()!=ticket||ticket.discarded||ticket.nativeClaimed)
                return false;
            ticket.nativeClaimed=true;
            return true;
        }
    }

    /**
     * Worker-only completion after its actual operation returned. Old tickets
     * cannot release another worker's reservation, including after recreation.
     */
    static boolean finish(Ticket ticket){
        if(ticket==null)return false;
        synchronized(ticket){
            if(ticket.stage!=Stage.DISPATCHED||worker.get()!=ticket)return false;
            ticket.stage=Stage.FINISHED;
            return worker.compareAndSet(ticket,null);
        }
    }

    /**
     * Consume one finished exact active result only if still foreground and in
     * the same session/request/generation. An old object cannot consume a new
     * attempt. A matching finished object that is no longer current is retired,
     * never held for delivery on a later resume.
     */
    boolean complete(Ticket ticket,long session,long request,long generation,boolean foreground){
        if(ticket==null||ticket!=active)return false;
        synchronized(ticket){
            if(ticket.stage!=Stage.FINISHED)return false;
            active=null;
            return !destroyed&&foreground&&ticket.matches(session,request,generation);
        }
    }

    CancelResult destroy(){
        destroyed=true;
        return cancel(active);
    }
}
