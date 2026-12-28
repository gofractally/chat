// Offline transport smoke test, from the Chat checkout:
// PSIDE_SDK=/path/to/PsiDE CHROME=/path/to/Chrome node tests/call-loopback.cjs
// Requires esbuild and playwright-core on NODE_PATH. Two fresh, isolated
// browser contexts use the real UI and WebRTC, Chromium's fake camera and
// microphone and an in-memory signaling double. No peer service or account,
// no real device permissions. The separate plugin suites cover signaling.
const { chromium } = require("playwright-core");
const { build } = require("esbuild");
const { resolve } = require("node:path");
const fs = require("node:fs");
const assert = require("node:assert/strict");

const shell = `import {createRoot} from "react-dom/client";
import {ChatProvider} from "./ui/src/hooks/use-chat";
import {RouterProvider, createMemoryRouter} from "./ui/vendor/router.mjs";
import {FakePlugin, hex16} from "./tests/test/fake-plugin";
import {routes} from "./ui/src/app";
import {liveRtc} from "./ui/src/rtc/live";
const { user, peer, kind } = window.args;
const plugin = new FakePlugin(user).ready().contact(peer).dm(1,peer);
const original = plugin.call.bind(plugin);
plugin.call = (method, args) => method.startsWith("call_") ? window.signal(method,args) : original(method,args);
window.dispatch = (event, item) => plugin.emit(event,item);
window.pcs = [];
window.tracks = [];
const rtc = liveRtc({
    peer: {present:async()=>{},isPresent:async()=>true,iceServers:async()=>({stun:[],turn:[]})},
    make(config) {
        const pc = new RTCPeerConnection(config);
        window.pcs.push(pc);
        return pc;
    },
    media: {devices:{
        enumerateDevices: () => navigator.mediaDevices.enumerateDevices(),
        async getUserMedia(constraints) {
            const stream = await navigator.mediaDevices.getUserMedia(constraints);
            window.tracks.push(...stream.getTracks());
            return stream;
        },
    }},
});
const path=user==="alice" ? "/new/bob?call="+kind+"&as=alice" : "/c/"+hex16(1);
const router=createMemoryRouter(routes,{initialEntries:[path]});
createRoot(document.getElementById("root")).render(<ChatProvider user={user} plugin={plugin} rtc={rtc} behind="" proceed={()=>{}}>
    <RouterProvider router={router} />
</ChatProvider>);
`;

async function bundle() {
    const sdk = resolve(process.env.PSIDE_SDK, "sdk/deps");
    const alias = { "@psibase/common-lib": resolve("tests/test/common-lib.ts") };
    for (const dep of ["react","react/jsx-runtime","react-dom","react-dom/client"])
        alias[dep] = resolve(sdk, dep.replace("/", "-") + ".js");
    const out = await build({ stdin: { contents: shell, loader: "tsx", resolveDir: process.cwd() },
        bundle: true, write: false, jsx: "automatic", alias });
    return out.outputFiles[0].text;
}

async function run(browser, script, kind) {
    const video = kind === "video";
    const call = "b8".repeat(16), leg = "55".repeat(8), conv = "0".repeat(31)+"1";
    const names = ["alice","bob"], pages = {}, flags = {}, fps = {}, problems = [];
    let verified = false;
    const emit = (to, event, data) => pages[to].evaluate(([event,data]) => window.dispatch(event,data),[event,data]);
    const update = async (stage) => Promise.all(names.map(user => {
        const other = user==="alice" ? "bob":"alice";
        const state = stage==="ringing" ? user==="alice" ? "ringing-out":"ringing-in" : stage;
        const info = {call,conv,group:false,from:"alice",outgoing:user==="alice",video,state,reason:"",
            at_ms:Date.now(),active_ms:verified?Date.now():0,verified,audio:flags[user].audio,camera:flags[user].video,
            peers:[{account:other,device:"",leg,state:stage,verified,...flags[other]}]};
        return emit(user,"call",{info});
    }));
    for (const user of names) {
        flags[user] = {audio:true,video};
        const peer = user==="alice"?"bob":"alice";
        const context = await browser.newContext({viewport:{width:420,height:780}});
        const page = pages[user] = await context.newPage();
        page.setDefaultTimeout(12000);
        page.on("pageerror",error => problems.push(error.message));
        await page.addInitScript(args => { window.args=args; },{user,peer,kind});
        await page.exposeFunction("signal",async (method,args) => {
            if (method==="call_start") {
                assert.equal(user,"alice");
                assert.equal(args.video,video);
                await update("ringing");
                return call;
            }
            assert.equal(args.call,call);
            if(method==="call_accept") {
                assert.equal(user,"bob");
                assert.equal(args.video,video);
                await update("connecting");
                await emit("alice","call_offer",{call,leg,account:"bob"});
            } else if(method==="call_local") {
                await emit(peer,user==="alice"?"call_answer":"call_accept",{call,leg,account:user,sdp:args.sdp});
            } else if(method==="call_connected") {
                fps[user]=args;
            } else if(method==="call_media") {
                flags[user]={audio:args.audio,video:args.video};
                await update("active");
            } else if(method==="call_hangup") await update("ended");
            else problems.push(method);
            return null;
        });
        await page.route("**/*", request => {
            const url=new URL(request.request().url());
            if (url.hostname!=="chat.test") return request.abort();
            switch(url.pathname) {
                case "/": return request.fulfill({contentType:"text/html",body:'<html><head><script src="/robot.js"></script>'+
                    '<style>'+fs.readFileSync("ui/src/chat.css","utf8")+'</style></head><body><div id="root"></div><script src="/test.js"></script></body></html>'});
                case "/robot.js": return request.fulfill({contentType:"application/javascript", path:"site/account-robots.js"});
                case "/test.js": return request.fulfill({contentType:"application/javascript",body:script});
                default: return request.abort();
            }
        });
        await page.goto("https://chat.test/");
    }
    const {alice,bob}=pages;
    const button=(page,name)=>page.getByRole("button",{name,exact:true});
    const noMedia=async page=>assert.equal(await page.evaluate(()=>window.tracks.length),0);
    await bob.getByTestId("conversation").waitFor();
    await alice.getByTestId("recipient-open").waitFor();
    await noMedia(alice); await noMedia(bob);
    await alice.getByTestId("recipient-open").click();
    await button(bob,"Accept").waitFor();
    await noMedia(bob);
    await button(bob,"Accept").click();
    const until=Date.now()+16000;
    while((!fps.alice || !fps.bob) && Date.now()<until && !problems.length) await new Promise(done=>setTimeout(done,40));
    assert.deepEqual(problems,[]);
    assert.ok(fps.alice && fps.bob,"Both peers must report their actual transport descriptions");
    assert.equal(fps.alice.fp_local,fps.bob.fp_remote);
    assert.equal(fps.bob.fp_local,fps.alice.fp_remote);
    for(const p of [alice,bob]) {
        assert.equal(await p.getByTestId("remote-media").count(),0);
        assert.equal(await p.evaluate(()=>window.pcs[0].getSenders().some(sender=>sender.track)),false);
    }
    verified=true;
    await update("active");
    for(const p of [alice,bob]) {
        await p.getByTestId("call-verified").waitFor();
        await p.waitForFunction(async video => {
            const el=document.querySelector('[data-testid="remote-media"]');
            if (!el || el.paused || !(el.currentTime>0) || (video && !el.videoWidth)) return false;
            const stats=Array.from((await window.pcs[0].getStats()).values());
            const received=kind=>stats.some(s=>s.type==="inbound-rtp" && s.kind===kind && s.bytesReceived>0);
            return received("audio") && (!video || received("video"));
        },video);
        if(video) assert.equal(await p.getByTestId("local-media").evaluate(el=>el.muted),true);
    }
    await button(alice,"Mute").click();
    await alice.waitForFunction(()=>!window.pcs[0].getSenders().some(s=>s.track?.kind==="audio"));
    await button(alice,"Unmute").click();
    await alice.waitForFunction(()=>window.pcs[0].getSenders().some(s=>s.track?.kind==="audio"&&s.track.enabled));
    if(video) {
        await button(alice,"Camera off").click();
        await alice.waitForFunction(()=>window.tracks.some(t=>t.kind==="video"&&t.readyState==="ended"));
        await button(alice,"Camera on").click();
        await alice.waitForFunction(()=>window.pcs[0].getSenders().some(s=>s.track?.kind==="video"&&s.track.readyState==="live"));
        await bob.waitForFunction(()=>document.querySelector('[data-testid="remote-media"]')?.videoWidth>0);
    }
    await button(alice,"Hang up").click();
    for(const p of [alice,bob]) {
        await p.waitForFunction(()=>window.pcs.every(pc=>pc.connectionState==="closed") && window.tracks.every(t=>t.readyState==="ended"));
        assert.equal(await p.getByTestId("remote-media").count(),0);
        await p.context().close();
    }
    assert.deepEqual(problems,[]);
    console.log(kind, "PASS — no early capture or send, two-way RTP and playback, controls and cleanup");
}

(async()=>{
    const script=await bundle();
    const browser=await chromium.launch({headless:true,executablePath:process.env.CHROME,args:[
        "--use-fake-device-for-media-stream","--use-fake-ui-for-media-stream","--mute-audio"
    ]});
    try { for(const kind of ["voice","video"]) await run(browser,script,kind); }
    finally {await browser.close();}
})().catch(error=>{console.error(error);process.exitCode=1;});
