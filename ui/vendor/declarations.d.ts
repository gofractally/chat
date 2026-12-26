// Only the symbols exported by the two offline ESM bundles are available.
// The route declarations describe Chat's use of React Router v6.
declare module "*vendor/router.mjs" {
    import type { AnchorHTMLAttributes, ReactElement, ReactNode } from "react";

    export interface RouteObject {
        path: string;
        element: ReactNode;
        children?: RouteObject[];
    }
    export interface Router {
        navigate(path: string, options?: { replace?: boolean }): Promise<void>;
        dispose(): void;
    }
    export function createBrowserRouter(routes: RouteObject[]): Router;
    export function createMemoryRouter(routes: RouteObject[], options?: { initialEntries?: string[] }): Router;
    export function RouterProvider(props: { router: Router }): ReactElement | null;
    export function Outlet(): ReactElement | null;
    export function Link(props: Omit<AnchorHTMLAttributes<HTMLAnchorElement>, "href"> & { to: string }): ReactElement;
    export function useParams(): Readonly<Record<string, string | undefined>>;
    export function useLocation(): Readonly<{ pathname: string; search: string; hash: string }>;
    export function useNavigate(): (path: string, options?: { replace?: boolean }) => void;
}

declare module "*vendor/icons.mjs" {
    import type { ComponentType, SVGProps } from "react";
    type Icon = ComponentType<SVGProps<SVGSVGElement> & { size?: string | number; absoluteStrokeWidth?: boolean }>;
    export const ArrowDown: Icon;
    export const ArrowLeft: Icon;
    export const Camera: Icon;
    export const Check: Icon;
    export const Clock: Icon;
    export const CornerUpLeft: Icon;
    export const Download: Icon;
    export const Info: Icon;
    export const KeyRound: Icon;
    export const Lock: Icon;
    export const LogOut: Icon;
    export const MessageCircle: Icon;
    export const MessageSquarePlus: Icon;
    export const Mic: Icon;
    export const MicOff: Icon;
    export const MoreHorizontal: Icon;
    export const Paperclip: Icon;
    export const Phone: Icon;
    export const PhoneMissed: Icon;
    export const PhoneOff: Icon;
    export const Plus: Icon;
    export const RefreshCw: Icon;
    export const RotateCw: Icon;
    export const Search: Icon;
    export const SendHorizontal: Icon;
    export const ShieldAlert: Icon;
    export const ShieldCheck: Icon;
    export const SmilePlus: Icon;
    export const Trash2: Icon;
    export const UserMinus: Icon;
    export const UsersRound: Icon;
    export const Video: Icon;
    export const VideoOff: Icon;
    export const X: Icon;
}
