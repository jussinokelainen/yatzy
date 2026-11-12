import { vi } from "vitest";

export type FetchHandler = (
    url: string,
    init: RequestInit,
) => Response | Promise<Response>;

export type FetchRoutes = Record<string, Response | FetchHandler>;

export function jsonResponse(data: unknown, status = 200): Response {
    return new Response(JSON.stringify(data), {
        status,
        headers: { "Content-Type": "application/json" },
    });
}

export function textResponse(body: string, status = 200): Response {
    return new Response(body, { status });
}

function urlOf(input: RequestInfo | URL): string {
    if (typeof input === "string") {
        return input;
    }
    if (input instanceof URL) {
        return input.toString();
    }
    return input.url;
}

// Replaces the global fetch with a small router. Keys are "METHOD /path",
// so a test can give every request its own answer.
export function mockFetch(routes: FetchRoutes) {
    const fetchMock = vi.fn(
        async (input: RequestInfo | URL, init?: RequestInit) => {
            const url = urlOf(input);
            const method = init?.method ?? "GET";
            const route = routes[`${method} ${url}`];

            if (route === undefined) {
                return jsonResponse({ error: `unhandled ${method} ${url}` }, 404);
            }

            if (typeof route === "function") {
                return route(url, init ?? {});
            }

            return route;
        },
    );

    vi.stubGlobal("fetch", fetchMock);
    return fetchMock;
}

export function startGameResponse(overrides: Record<string, unknown> = {}) {
    return {
        success: true,
        clickedarray: Array(15).fill(false),
        scorearray: Array(15).fill(0),
        dice: [0, 0, 0, 0, 0],
        locked: [false, false, false, false, false],
        roll_count: 0,
        total: 0,
        subtotal: 0,
        ...overrides,
    };
}
