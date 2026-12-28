// Record deep links without opening another app in the offline test frame.
export const opened: [string,string][] = [];
export const dock = { open(app: string, path: string) { opened.push([app,path]); } };
export { openSettings, settingsPath } from "../shared/settings.ts";
