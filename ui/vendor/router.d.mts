// Only the symbols exported by the two offline ESM bundles are available.
// The route declarations describe Chat's use of React Router v6.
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
