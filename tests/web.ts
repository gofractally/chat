import "../site/account-robots.js";
import "./core.test";
import "./storage";
import { run } from "./spec";
import "./app.test.tsx";
import "./components/people-picker.test.tsx";
import "./identity.test.ts";
import "./lib/group-picture.test.ts";
import "./lib/grow.test.ts";
import "./lib/room-approval.test.ts";
import "./main.test.ts";
import "./peer.test.ts";
import "./rtc/live.test.ts";
import "./rtc/ice.test.ts";
import "./rtc/media.test.ts";
import "./rtc/none.test.ts";

await run();
