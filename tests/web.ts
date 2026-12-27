import "./core.test";
import "./storage";
import { run } from "./spec";
import "./app.test.tsx";
import "./room-ui.test.tsx";
import "./components/people-picker.test.tsx";
import "./identity.test.ts";
import "./lib/group-picture.test.ts";
import "./lib/grow.test.ts";
import "./main.test.ts";
import "./peer.test.ts";
import "./rtc/live.test.ts";
import "./rtc/supervised.test.ts";
import "./rtc/none.test.ts";

import "./lib/room-mesh.test.ts";
import "./lib/room-discovery.test.ts";
import "./lib/room-wire.test.ts";
import "./lib/room-order.test.ts";
import "./lib/room-notifications.test.ts";
import "./lib/room-work.test.ts";
import "./lib/reservations.test.ts";

await run();
