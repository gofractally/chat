// Regenerate the offline router and icons. React is supplied once by PsiDE.
import process from "node:process";
import {build} from "esbuild";
import {readFile,writeFile} from "node:fs/promises";
const file = "../ui/vendor/router.mjs";
await build({
    stdin: {resolveDir:process.cwd(), contents:'export {Link,Outlet,RouterProvider,createBrowserRouter,createMemoryRouter,useNavigate,useLocation,useParams} from "react-router-dom";'},
    format: "esm",
    bundle: true,
    external: ["react", "react-dom"],
    minify: true,
    platform: "browser",
    outfile: file,
    legalComments: "inline"
});
await build({
    stdin: {resolveDir:process.cwd(), contents:'export {ArrowDown,ArrowLeft,Camera,Check,Clock,CornerUpLeft,Download,Info,KeyRound,Lock,LogOut,MessageCircle,MessageSquarePlus,Mic,MicOff,MoreHorizontal,Paperclip,Phone,PhoneMissed,PhoneOff,Plus,RefreshCw,RotateCw,Search,SendHorizontal,ShieldAlert,ShieldCheck,SmilePlus,Trash2,UserMinus,UsersRound,Video,VideoOff,X} from "lucide-react";'},
    format: "esm",
    bundle: true,
    external: ["react"],
    minify: true,
    platform: "browser",
    outfile: "../ui/vendor/icons.mjs",
    legalComments: "inline"
});
const notices = [];
for (const name of ["react-router-dom", "react-router", "@remix-run/router","lucide-react"]) {
    const base = "node_modules/" + name + "/";
    const {version} = JSON.parse(await readFile(base + "package.json", "utf8"));
    notices.push(name+" "+version+"\n"+await readFile(base+(name==="lucide-react"?"LICENSE":"LICENSE.md"),"utf8"));
}
await writeFile("../site/DEPENDENCIES.txt", notices.join("\n"));
