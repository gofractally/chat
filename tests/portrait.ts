// PsiDE's offline test frame accepts only inline images. Replace the final
// URL after the production account and path validation has run.
import { publicPhoto as source } from "../ui/src/lib/portrait";
export { accountPattern } from "../ui/src/lib/portrait";
export const fixture = "data:image/svg+xml,%3Csvg xmlns='http://www.w3.org/2000/svg' width='1' height='1'/%3E";
export const publicPhoto = (account: string, path: string, block?: number) => {
    const url = source(account, path, block);
    return url ? fixture + "#" + url : "";
};
