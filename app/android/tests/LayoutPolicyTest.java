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
            int five=LayoutPolicy.navColumns(w,s,5);
            if(five!=3&&five!=5)throw new AssertionError("five tabs");
            if(five==5&&(w-12-4*5)/Math.max(1f,s)<340)throw new AssertionError("five-tab label squeeze");
            if(LayoutPolicy.rail(w,260,s)!=(w>=480))throw new AssertionError("short rail");
            if(LayoutPolicy.rail(w,340,s)!=(w>=480))throw new AssertionError("rail policy");
            checked++;
        }
        if(LayoutPolicy.navColumns(320,1f,5)!=3||LayoutPolicy.navColumns(360,1f,5)!=3
                ||LayoutPolicy.navColumns(393,1f,5)!=5||LayoutPolicy.navColumns(430,2f,5)!=3)
            throw new AssertionError("five-tab breakpoint");
        checked++;
        for(boolean a:new boolean[]{true,false}) for(boolean e:new boolean[]{true,false}) for(boolean same:new boolean[]{true,false}){
            if(LayoutPolicy.motionMs(a,e,same)!=(a&&e&&!same?180:0))throw new AssertionError("motion");
            checked++;
        }
        String[] privateScreens={"Select context notes","Review exact context","Local review approved","Context preparation history",
                "Vault source path","Vault source selection","Review vault source","Review Git note request",
                "Public Git note retrieval","Review downloaded Git note","Git note review approved","Git note import result",
                "Import with path label","Imported notes","Read note","Note relationships","Compare copies",
                "Choose comparison","Remove copy","Review Markdown","Review private note export",
                "Choose vault association anchor","Review vault association","Vault association saved",
                "Reconciliation label","Choose reconciliation copies","Local reconciliation result",
                "Choose sync comparison copies","Review local sync plan","Sync plan receipt","Sync plan history",
                "Review authenticated access","Authenticated Git credential entry","Authenticated Git read",
                "Review credentialed Git target","Review one-time Git read","One-time Git credential entry","Credentialed Git refs result",
                "Credentialed Git tree result","Replacement commit details","Review offline replacement",
                "Local replacement planned","Sync attempt journal","Review cancel planned attempt","Credentialed Git note review","Credentialed Git note reviewed","Sync readiness","Memory","Git conflict snapshot","Confirm keep private Git note","Credentialed Git note kept","Review historical checkout plan","Git tree result","Confirm isolated checkout publication","Private checkout publication pending","Private checkout publication result","Private checkout attempt history","Provider readiness","Register disconnected provider agent","Agents","Choose provider profile kind","Register disconnected provider profile","Review provider profile removal","Backend relay readiness","Local relay scope rehearsal"};
        for(String title:privateScreens){
            if(!LayoutPolicy.secureWindow(title))throw new AssertionError("private screen unprotected: "+title);
            checked++;
        }
        for(String title:new String[]{"Overview","Settings","Public Git remote",null}){
            if(LayoutPolicy.secureWindow(title))throw new AssertionError("unexpected private screen");
            checked++;
        }
        if(!LayoutPolicy.canClearSecureWindow(true,true,true,"Overview")
                ||LayoutPolicy.canClearSecureWindow(false,true,true,"Overview")
                ||LayoutPolicy.canClearSecureWindow(true,false,true,"Overview")
                ||LayoutPolicy.canClearSecureWindow(true,true,false,"Overview")
                ||LayoutPolicy.canClearSecureWindow(true,true,true,"Read note"))
            throw new AssertionError("private frame clearing guard");
        checked++;
        // Even a renamed/unclassified screen with literal private body or a
        // credential widget must latch protection; a delayed old draw cannot clear it.
        if(!LayoutPolicy.requiresPrivateBody(6)||LayoutPolicy.requiresPrivateBody(1)
                ||LayoutPolicy.canClearSecureWindow(true,true,true,"Overview",true)
                ||!LayoutPolicy.canClearSecureWindow(true,true,true,"Overview",false))
            throw new AssertionError("private body latch");
        checked++;
        if(!LayoutPolicy.canDeliverAuthenticatedStatus(true,true,7,7,10,10)
                ||LayoutPolicy.canDeliverAuthenticatedStatus(false,true,7,7,10,10)
                ||LayoutPolicy.canDeliverAuthenticatedStatus(true,false,7,7,10,10)
                ||LayoutPolicy.canDeliverAuthenticatedStatus(true,true,7,8,10,10)
                ||LayoutPolicy.canDeliverAuthenticatedStatus(true,true,7,7,10,11)
                ||LayoutPolicy.canDeliverAuthenticatedStatus(true,true,0,0,10,10))
            throw new AssertionError("foreground exact auth callback");
        checked++;
        // An old queued callback can otherwise pass the foreground/session/
        // request test after onPause followed by onResume with the same token.
        if(!LayoutPolicy.canDeliverAuthenticatedStatus(true,true,7,7,10,10,4,4)
                ||LayoutPolicy.canDeliverAuthenticatedStatus(true,true,7,7,10,10,4,5)
                ||LayoutPolicy.canDeliverAuthenticatedStatus(true,true,7,7,10,10,5,4))
            throw new AssertionError("auth lifecycle epoch");
        checked++;
        // A delayed click from the old confirmation view must not execute a
        // numeric action index against a newly mounted native controller page.
        if(!LayoutPolicy.canDispatchMountedAction(true,true,true,7)
                ||LayoutPolicy.canDispatchMountedAction(false,true,true,7)
                ||LayoutPolicy.canDispatchMountedAction(true,false,true,7)
                ||LayoutPolicy.canDispatchMountedAction(true,true,false,7)
                ||LayoutPolicy.canDispatchMountedAction(true,true,true,0))
            throw new AssertionError("stale mounted action");
        checked++;
        for(String title:new String[]{"Review credentialed Git target","Review one-time Git read",
                "One-time Git credential entry","Credentialed Git refs result","Credentialed Git tree result",
                "Credentialed Git note review","Credentialed Git note reviewed","Confirm keep private Git note",
                "Credentialed Git note kept"}){
            if(!LayoutPolicy.transientCredentialedScreen(title)||!LayoutPolicy.secureWindow(title))
                throw new AssertionError("transient credentialed screen lifecycle");
            checked++;
        }
        if(LayoutPolicy.transientCredentialedScreen("Imported notes")
                ||LayoutPolicy.transientCredentialedScreen("Read note")
                ||LayoutPolicy.transientCredentialedScreen(null))
            throw new AssertionError("durable private reader is not transient credential state");
        checked++;
        if(!LayoutPolicy.detachTransientReview("Review historical checkout plan")
                ||!LayoutPolicy.detachTransientReview("Confirm isolated checkout publication")
                ||!LayoutPolicy.detachTransientReview("Private checkout publication pending")
                ||!LayoutPolicy.detachTransientReview("Private checkout publication result")
                ||!LayoutPolicy.checkoutPendingScreen("Private checkout publication pending")
                ||LayoutPolicy.checkoutPendingScreen("Confirm isolated checkout publication")
                ||LayoutPolicy.checkoutPendingScreen("Private checkout publication result")
                ||!LayoutPolicy.detachTransientReview("Git tree result")
                ||!LayoutPolicy.detachTransientReview("Confirm keep private Git note")
                ||LayoutPolicy.transientCredentialedScreen("Review historical checkout plan")
                ||LayoutPolicy.detachTransientReview("Read note")
                ||LayoutPolicy.detachTransientReview("Private checkout attempt history")
                ||LayoutPolicy.detachTransientReview("Vault source selection")
                ||LayoutPolicy.detachTransientReview("Review private note export")
                ||LayoutPolicy.detachTransientReview(null))
            throw new AssertionError("checkout lifecycle and independent picker workflows");
        checked++;
        if(LayoutPolicy.checkoutPendingScreen("Private checkout attempt history")
                ||LayoutPolicy.checkoutPublicationScreen("Private checkout attempt history")
                ||LayoutPolicy.reviewPageAnchor("Private checkout attempt history","Checkout attempts page 2 of 5",1)
                ||LayoutPolicy.reviewPageAnchor("Private checkout attempt history","Attempts page 2 of 5",2)
                ||LayoutPolicy.reviewPageAnchor("Private checkout attempt history","Checkout attempts page 0 of 5",2)
                ||LayoutPolicy.reviewPageButton("Private checkout attempt history","Retry publication"))
            throw new AssertionError("checkout history metadata-only paging");
        checked++;
        if(LayoutPolicy.reviewPageAnchor("Review historical checkout plan","Review page 2 of 4",1)
                ||LayoutPolicy.reviewPageAnchor("Review historical checkout plan","Review page 0 of 4",2)
                ||LayoutPolicy.reviewPageAnchor("Review historical checkout plan","Review page 2 of 4 extra",2)
                ||LayoutPolicy.reviewPageButton("Review historical checkout plan","Publish checkout")
                ||LayoutPolicy.reviewPageButton("Review historical checkout plan","Keep note"))
            throw new AssertionError("checkout exact page heading and nonapproval controls");
        checked++;
        if(!LayoutPolicy.exactPrivateInput("Vault source path")||!LayoutPolicy.exactPrivateInput("Import with path label")
                ||!LayoutPolicy.exactPrivateInput("Reconciliation label")||LayoutPolicy.exactPrivateInput("New task")||LayoutPolicy.exactPrivateInput(null))
            throw new AssertionError("exact path inputs");
        checked++;
        if(!LayoutPolicy.exactPrivateInput("Review credentialed Git target")
                ||!LayoutPolicy.credentialTargetInput("Review credentialed Git target")
                ||LayoutPolicy.credentialTargetInput("One-time Git credential entry")
                ||LayoutPolicy.preserveInputDraft(true,true,"Review credentialed Git target"))
            throw new AssertionError("credential target input must not restore after lifecycle");
        checked++;
        if(!LayoutPolicy.providerProfileInput("Register disconnected provider agent")
                ||!LayoutPolicy.exactPrivateInput("Register disconnected provider agent")
                ||LayoutPolicy.providerProfileInput("Provider readiness")
                ||LayoutPolicy.providerProfileInput("Agents")
                ||LayoutPolicy.preserveInputDraft(true,true,"Register disconnected provider agent")
                ||!LayoutPolicy.detachTransientReview("Register disconnected provider agent")
                ||LayoutPolicy.detachTransientReview("Provider readiness")
                ||LayoutPolicy.detachTransientReview("Agents"))
            throw new AssertionError("provider profile metadata only; no lifecycle draft restoration");
        checked++;
        if(!LayoutPolicy.ordinaryInputAllowed("Register disconnected provider agent","Agent display name",false,false)
                ||LayoutPolicy.ordinaryInputAllowed("Register disconnected provider agent","Agent display name",true,false)
                ||LayoutPolicy.ordinaryInputAllowed("Register disconnected provider agent","Agent display name",false,true)
                ||LayoutPolicy.ordinaryInputAllowed("Register disconnected provider agent","API key",false,false)
                ||LayoutPolicy.ordinaryInputAllowed("Register disconnected provider agent","Token",false,false)
                ||LayoutPolicy.ordinaryInputAllowed("Provider readiness","Agent display name",false,false)
                ||!LayoutPolicy.ordinaryInputAllowed("Read note","Search",false,false))
            throw new AssertionError("provider input is exact nonsecret name only");
        checked++;
        if(!LayoutPolicy.providerProfileInput("Register disconnected provider profile")
                ||!LayoutPolicy.exactPrivateInput("Register disconnected provider profile")
                ||LayoutPolicy.preserveInputDraft(true,true,"Register disconnected provider profile")
                ||!LayoutPolicy.detachTransientReview("Register disconnected provider profile")
                ||!LayoutPolicy.detachTransientReview("Review provider profile removal")
                ||!LayoutPolicy.detachTransientReview("Choose provider profile kind"))
            throw new AssertionError("profile registration/removal lifecycle");
        checked++;
        if(!LayoutPolicy.ordinaryInputAllowed("Register disconnected provider profile","Profile label",false,false)
                ||LayoutPolicy.ordinaryInputAllowed("Register disconnected provider profile","Agent display name",false,false)
                ||LayoutPolicy.ordinaryInputAllowed("Register disconnected provider agent","Profile label",false,false)
                ||LayoutPolicy.ordinaryInputAllowed("Register disconnected provider profile","Profile label",true,false)
                ||LayoutPolicy.ordinaryInputAllowed("Register disconnected provider profile","Profile label",false,true)
                ||LayoutPolicy.ordinaryInputAllowed("Register disconnected provider profile","API key",false,false)
                ||LayoutPolicy.ordinaryInputAllowed("Review provider profile removal","Profile label",false,false)
                ||LayoutPolicy.ordinaryInputAllowed("Choose provider profile kind","Profile label",false,false))
            throw new AssertionError("profile only exact nonsecret label input");
        checked++;
        if(!LayoutPolicy.backendRelayReadinessScreen("Backend relay readiness")
                ||LayoutPolicy.backendRelayReadinessScreen("Provider readiness")
                ||!LayoutPolicy.detachTransientReview("Backend relay readiness")
                ||LayoutPolicy.providerProfileInput("Backend relay readiness")
                ||LayoutPolicy.preserveInputDraft(true,true,"Backend relay readiness")
                ||LayoutPolicy.ordinaryInputAllowed("Backend relay readiness","URL",false,false)
                ||LayoutPolicy.ordinaryInputAllowed("Backend relay readiness","Token",false,false)
                ||LayoutPolicy.ordinaryInputAllowed("Backend relay readiness","Agent display name",false,false)
                ||LayoutPolicy.ordinaryInputAllowed("Backend relay readiness","Port",true,false)
                ||LayoutPolicy.ordinaryInputAllowed("Backend relay readiness","Context",false,true)
                ||LayoutPolicy.checkoutPendingScreen("Backend relay readiness")
                ||LayoutPolicy.pagedReview("Backend relay readiness"))
            throw new AssertionError("backend readiness private read-only lifecycle; no execution/input");
        checked++;
        if(!LayoutPolicy.localRelayScopeRehearsalScreen("Local relay scope rehearsal")
                ||LayoutPolicy.localRelayScopeRehearsalScreen("Backend relay readiness")
                ||!LayoutPolicy.detachTransientReview("Local relay scope rehearsal")
                ||LayoutPolicy.providerProfileInput("Local relay scope rehearsal")
                ||LayoutPolicy.preserveInputDraft(true,true,"Local relay scope rehearsal")
                ||LayoutPolicy.ordinaryInputAllowed("Local relay scope rehearsal","URL",false,false)
                ||LayoutPolicy.ordinaryInputAllowed("Local relay scope rehearsal","Token",false,false)
                ||LayoutPolicy.ordinaryInputAllowed("Local relay scope rehearsal","Prompt",false,true)
                ||LayoutPolicy.ordinaryInputAllowed("Local relay scope rehearsal","Port",true,false)
                ||LayoutPolicy.checkoutPendingScreen("Local relay scope rehearsal")
                ||LayoutPolicy.pagedReview("Local relay scope rehearsal"))
            throw new AssertionError("local relay rehearsal private synthetic read-only lifecycle");
        checked++;
        for(String title:new String[]{"Review backend connection","Backend catalog observation",
                "Review backend pairing","Backend pairing observation","Review paired catalog read",
                "Choose backend enrollment metadata","Verify backend fingerprint","Enter one-time pairing code"}) {
            if(!LayoutPolicy.secureWindow(title)||!LayoutPolicy.detachTransientReview(title)
                    ||LayoutPolicy.canClearSecureWindow(true,true,true,title)
                    ||LayoutPolicy.preserveInputDraft(true,true,title)
                    ||LayoutPolicy.exactPrivateInput(title)
                    ||LayoutPolicy.pagedReview(title))
                throw new AssertionError("relay review privacy and lifecycle");
            checked++;
            for(String field:new String[]{"Pairing code","Token","URL","CA","Provider key","Project","Prompt"})
                for(boolean numeric:new boolean[]{false,true})
                    for(boolean multiline:new boolean[]{false,true}) {
                        if(LayoutPolicy.ordinaryInputAllowed(title,field,numeric,multiline))
                            throw new AssertionError("relay review never accepts generic input");
                        checked++;
                    }
        }
        if(!LayoutPolicy.privateDraftInput("Replacement commit details")
                ||!LayoutPolicy.exactPrivateInput("Replacement commit details")
                ||LayoutPolicy.privateDraftInput("Review offline replacement")
                ||LayoutPolicy.privateDraftInput("One-time Git credential entry")
                ||LayoutPolicy.preserveInputDraft(true,true,"Replacement commit details"))
            throw new AssertionError("private draft must not restore Java state");
        checked++;
        for(String title:new String[]{"Agent chat","Shared task channel","Record local chat entry","Record task message"}){
            if(!LayoutPolicy.secureWindow(title)||LayoutPolicy.canClearSecureWindow(true,true,true,title)
                    ||!LayoutPolicy.detachTransientReview(title)||LayoutPolicy.preserveInputDraft(true,true,title)||LayoutPolicy.offlineReplacementScreen(title))
                throw new AssertionError("collaboration privacy and isolated layout: "+title);
            boolean compose=title.startsWith("Record ");
            if(LayoutPolicy.privateDraftInput(title)!=compose||LayoutPolicy.exactPrivateInput(title)!=compose)
                throw new AssertionError("collaboration compose lifecycle");
            for(String field:new String[]{"Message","API key","Token","Commit message","Profile label"})
                for(boolean numeric:new boolean[]{false,true})
                    for(boolean multiline:new boolean[]{false,true}){
                        boolean allowed=compose&&field.equals("Message")&&!numeric&&multiline;
                        if(LayoutPolicy.ordinaryInputAllowed(title,field,numeric,multiline)!=allowed)
                            throw new AssertionError("exact collaboration field scope");
                        checked++;
                    }
            checked++;
        }
        for(String title:new String[]{"External coordination","Import bridge observation","Review bridge observation"}){
            boolean compose=title.equals("Import bridge observation");
            if(!LayoutPolicy.secureWindow(title)||!LayoutPolicy.detachTransientReview(title)
                    ||LayoutPolicy.canClearSecureWindow(true,true,true,title)
                    ||LayoutPolicy.preserveInputDraft(true,true,title)||LayoutPolicy.offlineReplacementScreen(title)
                    ||LayoutPolicy.privateDraftInput(title)!=compose||LayoutPolicy.exactPrivateInput(title)!=compose)
                throw new AssertionError("bridge review privacy and lifecycle: "+title);
            for(String field:new String[]{"Observation metadata","Body","Token","API key","Message"})
                for(boolean numeric:new boolean[]{false,true})
                    for(boolean multiline:new boolean[]{false,true}){
                        if(LayoutPolicy.ordinaryInputAllowed(title,field,numeric,multiline)
                                !=(compose&&field.equals("Observation metadata")&&!numeric&&multiline))
                            throw new AssertionError("bridge field allow-list");
                        checked++;
                    }
            checked++;
        }
        for(String title:new String[]{"Replacement commit details","Review offline replacement","Local replacement planned",
                "Sync attempt journal","Review cancel planned attempt"}){
            if(!LayoutPolicy.offlineReplacementScreen(title))throw new AssertionError("offline replacement screen");
            checked++;
        }
        if(!LayoutPolicy.reviewPageAnchor("Review offline replacement","Review page 2 of 5",1)
                ||!LayoutPolicy.reviewPageAnchor("Sync attempt journal","Attempts page 2 of 5",2))
            throw new AssertionError("offline page heading/secondary metadata");
        checked++;
        if(LayoutPolicy.offlineReplacementScreen("One-time Git credential entry")
                ||LayoutPolicy.offlineReplacementScreen("Overview")
                ||LayoutPolicy.reviewPageAnchor("Sync attempt journal","Attempts page 2 of 5",6)
                ||LayoutPolicy.reviewPageAnchor("Review offline replacement","Review page 2 of 5",6))
            throw new AssertionError("offline source metadata only");
        checked++;
        if(!LayoutPolicy.preserveInputDraft(true,true,"Vault source path")
                ||LayoutPolicy.preserveInputDraft(false,true,"Vault source path")
                ||LayoutPolicy.preserveInputDraft(true,false,"Vault source path")
                ||LayoutPolicy.preserveInputDraft(true,true,"New task"))
            throw new AssertionError("path draft lifecycle");
        checked++;
        String[][] pages={{"Review exact context","Next review page","Previous review page","Page 2 of 3","2"},
                {"Review vault source","Next review page","Previous review page","Page 3 of 4","2"},
                {"Review downloaded Git note","Next note page","Previous note page","Note page 4 of 5","2"},
                {"Read note","Next text page","Previous text page","Copy 2 · Page 2 of 4","1"},
                {"Context preparation history","Next receipts","Previous receipts","Page 2 of 4","1"},
                {"Review private note export","Next export page","Previous export page","Review page 2 of 4","2"},
                {"Review local sync plan","Next review page","Previous review page","Review page 2 of 4","2"},
                {"Credentialed Git refs result","Next branches","Previous branches","Branches page 2 of 4","1"},
                {"Credentialed Git tree result","Next paths","Previous paths","Markdown paths page 3 of 6","2"},
                {"Credentialed Git note review","Next review page","Previous review page","Review page 2 of 4","1"},
                {"Review historical checkout plan","Next review page","Previous review page","Review page 2 of 4","2"},
                {"Review offline replacement","Next review page","Previous review page","Review page 2 of 4","2"},
                {"Sync attempt journal","Next attempts","Previous attempts","Attempts page 2 of 5","1"},
                {"Private checkout attempt history","Next attempts","Previous attempts","Checkout attempts page 2 of 5","2"},
                {"Provider readiness","Next profiles","Previous profiles","Profiles page 2 of 5","2"}};
        for(String[] page:pages){
            int role=Integer.parseInt(page[4]);
            if(!LayoutPolicy.pagedReview(page[0])
                    ||!LayoutPolicy.reviewPageButton(page[0],page[1])
                    ||!LayoutPolicy.reviewPageButton(page[0],page[2])
                    ||!LayoutPolicy.reviewPageAnchor(page[0],page[3],role)
                    ||LayoutPolicy.reviewPageAnchor(page[0],page[3],6)
                    ||LayoutPolicy.reviewPageButton(page[0],"Approve")
                    ||!LayoutPolicy.jumpReviewPage(true,false,page[0],page[0])
                    ||LayoutPolicy.jumpReviewPage(false,false,page[0],page[0])
                    ||LayoutPolicy.jumpReviewPage(true,true,page[0],page[0])
                    ||LayoutPolicy.jumpReviewPage(true,false,page[0],"Other"))
                throw new AssertionError("page navigation "+page[0]);
            checked++;
        }
        if(LayoutPolicy.reviewPageAnchor("Review downloaded Git note","Note page 2 of 5 extra",2)
                ||LayoutPolicy.reviewPageAnchor("Review vault source","Page 0 of 2",2)
                ||LayoutPolicy.reviewPageAnchor("Read note","Copy x · Page 2 of 3",1)
                ||LayoutPolicy.reviewPageButton("Settings","Next note page")
                ||LayoutPolicy.jumpReviewPage(true,false,"Settings","Settings"))
            throw new AssertionError("unrelated content must not jump");
        checked++;
        System.out.println("Layout policy: "+checked+" cases passed");
    }
}
