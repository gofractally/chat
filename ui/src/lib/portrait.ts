// Public portraits always use the account's exact local proxy path.
// A changing display name must never alter the rim or choose another face.
export const accountPattern = /^(?:(?=.{1,24}$)[a-z0-9]+(?:-[a-z0-9]+)*|#[a-z0-9]{13})$/;
export function publicPhoto(account:string, path:string, block = 0):string {
    if (!accountPattern.test(account) || !path) return "";
    const [base, version] = path.split("?", 2);
    if (base !== "/avatar/" + account) return "";
    const suffix = block > 0 ? "?v=" + block : /^v=[0-9]+$/.test(version || "") ? "?" + version : "";
    return "/proxy/profiles/avatar/" + encodeURIComponent(account) + suffix;
}
