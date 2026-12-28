import { why } from "../plugin";
import { MediaRefused } from "../rtc/types";

export function callError(error: unknown): string {
    if (!(error instanceof MediaRefused)) return why(error);
    const what = error.video ? "microphone and camera" : "microphone";
    switch (error.kind) {
        case "blocked": return "In Home settings, enable Chat under “May use the camera and microphone”. Reopen Chat and try again.";
        case "denied": return `Allow ${what} access in your browser’s settings and try again.`;
        case "none": return `Check that your ${what} can be found on this device.`;
        case "in-use": return `Your ${what} may be in use by another app. Close it and try again.`;
        case "unsupported": return "Calls need a browser with microphone support and a secure connection to Home.";
        case "no-relay": return "Calls need an available relay when relay-only mode is on. Check your relay in Settings.";
    }
}
