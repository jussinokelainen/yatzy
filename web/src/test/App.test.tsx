import { render, screen, waitFor } from "@testing-library/react";
import userEvent from "@testing-library/user-event";
import { MemoryRouter } from "react-router-dom";
import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";

import App from "../App";
import {
    isDiceRolling,
    setDiceRolling,
    setRollCountGlobal,
} from "../gameState";
import {
    jsonResponse,
    mockFetch,
    startGameResponse,
    textResponse,
    type FetchRoutes,
} from "./testUtils";

const loggedOut = () => jsonResponse({ logged_in: false });
const loggedIn = (username = "alice", allowed = true) =>
    jsonResponse({ logged_in: true, username, allowed });

function renderApp(initialPath: string, routes: FetchRoutes) {
    const fetchMock = mockFetch(routes);
    const view = render(
        <MemoryRouter initialEntries={[initialPath]}>
            <App />
        </MemoryRouter>,
    );
    return { ...view, fetchMock };
}

function requestedPaths(fetchMock: ReturnType<typeof mockFetch>): string[] {
    return fetchMock.mock.calls.map(([input]) => String(input));
}

function rollCounter(container: HTMLElement): Element {
    const rollButton = container.querySelector(".rollbtn-container");
    const counter = rollButton?.previousElementSibling;
    if (!counter) {
        throw new Error("the game screen has no roll counter");
    }
    return counter;
}

async function loginForm() {
    await screen.findByPlaceholderText("Username");
}

async function fillLogin(username = "alice", password = "secret") {
    await userEvent.type(screen.getByPlaceholderText("Username"), username);
    await userEvent.type(screen.getByPlaceholderText("Password"), password);
}

beforeEach(() => {
    setDiceRolling(false);
    setRollCountGlobal(0);
});

afterEach(() => {
    vi.useRealTimers();
});

describe("session and routing", () => {
    it("shows the login screen for a logged out visitor", async () => {
        renderApp("/", { "GET /api/me": loggedOut() });

        expect(
            await screen.findByRole("button", { name: "Create an account" }),
        ).toBeInTheDocument();
        expect(screen.getByPlaceholderText("Username")).toBeInTheDocument();
        expect(screen.getByPlaceholderText("Password")).toHaveAttribute(
            "type",
            "password",
        );
    });

    it("sends a logged in allowed player to the menu", async () => {
        const { fetchMock } = renderApp("/", {
            "GET /api/me": loggedIn(),
            "GET /gameapi/checkexistingprogress": jsonResponse({
                exists: false,
            }),
        });

        expect(
            await screen.findByRole("button", { name: "New game" }),
        ).toBeInTheDocument();
        expect(screen.getByText("Logged in as alice")).toBeInTheDocument();
        expect(
            screen.queryByRole("button", { name: "Continue game" }),
        ).not.toBeInTheDocument();
        expect(requestedPaths(fetchMock)).toContain(
            "/gameapi/checkexistingprogress",
        );
    });

    it("shows the pending screen for a logged in account that is not allowed", async () => {
        const { fetchMock } = renderApp("/", {
            "GET /api/me": loggedIn("alice", false),
        });

        expect(
            await screen.findByText("Your account is currently disabled"),
        ).toBeInTheDocument();
        expect(screen.getByText("Logged in as alice")).toBeInTheDocument();
        expect(
            screen.getByRole("button", { name: "Log out" }),
        ).toBeInTheDocument();
        expect(requestedPaths(fetchMock)).not.toContain(
            "/gameapi/checkexistingprogress",
        );
    });

    it("redirects between screens based on the account state", async () => {
        renderApp("/menu", { "GET /api/me": loggedOut() });
        expect(
            await screen.findByRole("button", { name: "Create an account" }),
        ).toBeInTheDocument();
    });

    it("redirects a pending account away from the menu", async () => {
        renderApp("/menu", { "GET /api/me": loggedIn("alice", false) });
        expect(
            await screen.findByText("Your account is currently disabled"),
        ).toBeInTheDocument();
    });

    it("redirects an allowed account away from the pending screen", async () => {
        renderApp("/pending", {
            "GET /api/me": loggedIn(),
            "GET /gameapi/checkexistingprogress": jsonResponse({
                exists: false,
            }),
        });

        expect(
            await screen.findByRole("button", { name: "New game" }),
        ).toBeInTheDocument();
    });

    it("redirects an unknown url to the start", async () => {
        renderApp("/not/a/page", { "GET /api/me": loggedOut() });

        expect(
            await screen.findByRole("button", { name: "Create an account" }),
        ).toBeInTheDocument();
    });

    it("treats a failed session check as logged out", async () => {
        renderApp("/", {
            "GET /api/me": jsonResponse({ error: "nope" }, 500),
        });

        expect(
            await screen.findByRole("button", { name: "Create an account" }),
        ).toBeInTheDocument();
    });
});

describe("logging in and registering", () => {
    it("requires both fields", async () => {
        const { fetchMock } = renderApp("/login", {
            "GET /api/me": loggedOut(),
        });
        await loginForm();
        const calls = fetchMock.mock.calls.length;

        await userEvent.click(screen.getByRole("button", { name: "Log in" }));

        expect(
            await screen.findByText("Username and password are required"),
        ).toBeInTheDocument();
        expect(fetchMock.mock.calls.length).toBe(calls);
    });

    it("logs in and goes to the menu", async () => {
        let meCalls = 0;
        const { fetchMock } = renderApp("/login", {
            "GET /api/me": () => {
                meCalls += 1;
                return meCalls === 1 ? loggedOut() : loggedIn();
            },
            "POST /api/login": jsonResponse({
                success: true,
                username: "alice",
                allowed: true,
            }),
            "GET /gameapi/checkexistingprogress": jsonResponse({
                exists: false,
            }),
        });
        await loginForm();

        await fillLogin("alice", "secret");
        await userEvent.click(screen.getByRole("button", { name: "Log in" }));

        expect(
            await screen.findByRole("button", { name: "New game" }),
        ).toBeInTheDocument();
        expect(fetchMock).toHaveBeenCalledWith(
            "/api/login",
            expect.objectContaining({
                method: "POST",
                body: JSON.stringify({
                    username: "alice",
                    password: "secret",
                }),
            }),
        );
    });

    it("shows the error of a failed login", async () => {
        renderApp("/login", {
            "GET /api/me": loggedOut(),
            "POST /api/login": jsonResponse(
                { error: "invalid username or password" },
                401,
            ),
        });
        await loginForm();

        await fillLogin("alice", "wrong");
        await userEvent.click(screen.getByRole("button", { name: "Log in" }));

        expect(
            await screen.findByText("invalid username or password"),
        ).toBeInTheDocument();
        expect(
            screen.queryByRole("button", { name: "New game" }),
        ).not.toBeInTheDocument();
    });

    it("falls back to a generic error when the answer has no json", async () => {
        renderApp("/login", {
            "GET /api/me": loggedOut(),
            "POST /api/login": textResponse("not json", 500),
        });
        await loginForm();

        await fillLogin();
        await userEvent.click(screen.getByRole("button", { name: "Log in" }));

        expect(
            await screen.findByText("Something went wrong"),
        ).toBeInTheDocument();
    });

    it("creates an account and shows the pending screen", async () => {
        let meCalls = 0;
        const { fetchMock } = renderApp("/login", {
            "GET /api/me": () => {
                meCalls += 1;
                return meCalls === 1 ? loggedOut() : loggedIn("newbie", false);
            },
            "POST /api/register": jsonResponse({
                success: true,
                username: "newbie",
                allowed: false,
            }),
        });
        await loginForm();

        await userEvent.click(
            screen.getByRole("button", { name: "Create an account" }),
        );
        expect(
            await screen.findByRole("button", { name: "Log in instead" }),
        ).toBeInTheDocument();

        await fillLogin("newbie", "password123");
        await userEvent.click(
            screen.getByRole("button", { name: "Create account" }),
        );

        expect(
            await screen.findByText("Your account is currently disabled"),
        ).toBeInTheDocument();
        expect(fetchMock).toHaveBeenCalledWith(
            "/api/register",
            expect.objectContaining({
                body: JSON.stringify({
                    username: "newbie",
                    password: "password123",
                }),
            }),
        );
    });

    it("can switch back from registering to logging in", async () => {
        renderApp("/login", { "GET /api/me": loggedOut() });
        await loginForm();

        await userEvent.click(
            screen.getByRole("button", { name: "Create an account" }),
        );
        await userEvent.click(
            screen.getByRole("button", { name: "Log in instead" }),
        );

        expect(
            screen.getByRole("button", { name: "Log in" }),
        ).toBeInTheDocument();
    });

    it("logs out from the menu", async () => {
        const { fetchMock } = renderApp("/", {
            "GET /api/me": loggedIn(),
            "GET /gameapi/checkexistingprogress": jsonResponse({
                exists: false,
            }),
            "POST /api/logout": jsonResponse({ success: true }),
        });

        await userEvent.click(
            await screen.findByRole("button", { name: "Log out" }),
        );

        expect(
            await screen.findByRole("button", { name: "Create an account" }),
        ).toBeInTheDocument();
        expect(requestedPaths(fetchMock)).toContain("/api/logout");
    });
});

describe("the menu and the game screen", () => {
    it("continues an existing game", async () => {
        const { fetchMock } = renderApp("/", {
            "GET /api/me": loggedIn(),
            "GET /gameapi/checkexistingprogress": jsonResponse({
                exists: true,
            }),
            "GET /gameapi/start": jsonResponse(
                startGameResponse({ dice: [1, 2, 3, 4, 5] }),
            ),
        });

        await userEvent.click(
            await screen.findByRole("button", { name: "Continue game" }),
        );

        expect(
            await screen.findByRole("button", { name: "Roll" }),
        ).toBeInTheDocument();
        expect(requestedPaths(fetchMock)).toContain("/gameapi/start");
    });

    it("starts a new game from the menu", async () => {
        const { fetchMock } = renderApp("/", {
            "GET /api/me": loggedIn(),
            "GET /gameapi/checkexistingprogress": jsonResponse({
                exists: true,
            }),
            "POST /gameapi/restart": jsonResponse({ success: true }),
            "GET /gameapi/start": jsonResponse(
                startGameResponse({ dice: [6, 5, 4, 3, 2] }),
            ),
        });

        await userEvent.click(
            await screen.findByRole("button", { name: "New game" }),
        );

        expect(
            await screen.findByRole("button", { name: "Roll" }),
        ).toBeInTheDocument();
        expect(requestedPaths(fetchMock)).toContain("/gameapi/restart");
    });

    it("restarts the game and returns to the menu", async () => {
        const { fetchMock } = renderApp("/game", {
            "GET /api/me": loggedIn(),
            "GET /gameapi/checkexistingprogress": jsonResponse({
                exists: false,
            }),
            "GET /gameapi/start": jsonResponse(
                startGameResponse({ dice: [1, 2, 3, 4, 5] }),
            ),
            "POST /gameapi/restart": jsonResponse({ success: true }),
        });

        await userEvent.click(
            await screen.findByRole("button", { name: "Restart game" }),
        );

        expect(
            await screen.findByRole("button", { name: "New game" }),
        ).toBeInTheDocument();
        expect(requestedPaths(fetchMock)).toContain("/gameapi/restart");
    });

    it("goes back to the menu when the game can not be loaded", async () => {
        renderApp("/game", {
            "GET /api/me": loggedIn(),
            "GET /gameapi/checkexistingprogress": jsonResponse({
                exists: false,
            }),
            "GET /gameapi/start": jsonResponse({ error: "no game" }, 500),
        });

        expect(
            await screen.findByRole("button", { name: "New game" }),
        ).toBeInTheDocument();
    });

    it("goes to the login screen when loading the game loses the session", async () => {
        renderApp("/game", {
            "GET /api/me": loggedIn(),
            "GET /gameapi/checkexistingprogress": jsonResponse({
                exists: false,
            }),
            "GET /gameapi/start": jsonResponse({ error: "expired" }, 401),
        });

        expect(
            await screen.findByRole("button", { name: "Create an account" }),
        ).toBeInTheDocument();
    });

    it("goes to the login screen when the progress check loses the session", async () => {
        renderApp("/", {
            "GET /api/me": loggedIn(),
            "GET /gameapi/checkexistingprogress": jsonResponse(
                { error: "expired" },
                401,
            ),
        });

        expect(
            await screen.findByRole("button", { name: "Create an account" }),
        ).toBeInTheDocument();
    });

    it("shows the final score after a game", async () => {
        const { fetchMock } = renderApp("/end", {
            "GET /api/me": loggedIn(),
            "GET /gameapi/checkexistingprogress": jsonResponse({
                exists: false,
            }),
            "GET /gameapi/getgamestats": jsonResponse({
                success: true,
                scorearray: Array(15).fill(0),
                total: 123,
                subtotal: 70,
            }),
        });

        expect(await screen.findByText("Game Over!")).toBeInTheDocument();
        expect(screen.getByText("Final score: 123")).toBeInTheDocument();
        expect(requestedPaths(fetchMock)).toContain("/gameapi/getgamestats");
    });

    it("goes back to the menu when there is no finished game", async () => {
        renderApp("/end", {
            "GET /api/me": loggedIn(),
            "GET /gameapi/checkexistingprogress": jsonResponse({
                exists: false,
            }),
            "GET /gameapi/getgamestats": jsonResponse({ error: "none" }, 404),
        });

        expect(
            await screen.findByRole("button", { name: "New game" }),
        ).toBeInTheDocument();
    });
});

describe("dice", () => {
    it("rolls the dice and shows the server values", async () => {
        const { container, fetchMock } = renderApp("/game", {
            "GET /api/me": loggedIn(),
            "GET /gameapi/checkexistingprogress": jsonResponse({
                exists: false,
            }),
            "GET /gameapi/start": jsonResponse(
                startGameResponse({ dice: [1, 1, 1, 1, 1] }),
            ),
            "POST /gameapi/rolldice": jsonResponse({
                success: true,
                values: [6, 6, 6, 6, 6],
            }),
        });

        await screen.findByRole("button", { name: "Roll" });
        expect(rollCounter(container)).toHaveTextContent("3");

        await userEvent.click(screen.getByRole("button", { name: "Roll" }));

        await waitFor(() =>
            expect(rollCounter(container)).toHaveTextContent("2"),
        );
        expect(requestedPaths(fetchMock)).toContain("/gameapi/rolldice");
        expect(fetchMock).toHaveBeenCalledWith(
            "/gameapi/rolldice",
            expect.objectContaining({ method: "POST" }),
        );

        // Wait for the animation timers to settle
        await waitFor(() => expect(isDiceRolling()).toBe(false), {
            timeout: 3000,
        });
        await waitFor(
            () => expect(document.querySelectorAll(".dice6")).toHaveLength(5),
            { timeout: 3000 },
        );
    });

    it("does not roll a fourth time", async () => {
        const { container, fetchMock } = renderApp("/game", {
            "GET /api/me": loggedIn(),
            "GET /gameapi/checkexistingprogress": jsonResponse({
                exists: false,
            }),
            "GET /gameapi/start": jsonResponse(
                startGameResponse({ roll_count: 3 }),
            ),
        });

        await screen.findByRole("button", { name: "Roll" });
        expect(rollCounter(container)).toHaveTextContent("0");

        await userEvent.click(screen.getByRole("button", { name: "Roll" }));

        expect(requestedPaths(fetchMock)).not.toContain("/gameapi/rolldice");
    });

    it("locks a die", async () => {
        const { container, fetchMock } = renderApp("/game", {
            "GET /api/me": loggedIn(),
            "GET /gameapi/checkexistingprogress": jsonResponse({
                exists: false,
            }),
            "GET /gameapi/start": jsonResponse(
                startGameResponse({ dice: [1, 2, 3, 4, 5] }),
            ),
            "POST /gameapi/lockdice/0": jsonResponse({
                success: true,
                locked: [true, false, false, false, false],
            }),
        });

        await screen.findByRole("button", { name: "Roll" });
        const die = container.querySelector(".dice1")?.closest("button");
        expect(die).not.toBeNull();

        await userEvent.click(die!);

        await waitFor(() =>
            expect(container.querySelectorAll(".locked")).toHaveLength(1),
        );
        expect(fetchMock).toHaveBeenCalledWith(
            "/gameapi/lockdice/0",
            expect.objectContaining({
                body: JSON.stringify({ locked: true }),
            }),
        );
    });

    it("does nothing when an empty die is clicked", async () => {
        const { container, fetchMock } = renderApp("/game", {
            "GET /api/me": loggedIn(),
            "GET /gameapi/checkexistingprogress": jsonResponse({
                exists: false,
            }),
            "GET /gameapi/start": jsonResponse(startGameResponse()),
        });

        await screen.findByRole("button", { name: "Roll" });
        const die = container.querySelector(".dice0")?.closest("button");

        await userEvent.click(die!);

        expect(
            requestedPaths(fetchMock).filter((path) =>
                path.includes("lockdice"),
            ),
        ).toHaveLength(0);
        expect(container.querySelectorAll(".locked")).toHaveLength(0);
    });

    it("goes to the login screen when locking loses the session", async () => {
        const { container } = renderApp("/game", {
            "GET /api/me": loggedIn(),
            "GET /gameapi/checkexistingprogress": jsonResponse({
                exists: false,
            }),
            "GET /gameapi/start": jsonResponse(
                startGameResponse({ dice: [1, 2, 3, 4, 5] }),
            ),
            "POST /gameapi/lockdice/0": jsonResponse({ error: "expired" }, 401),
        });

        await screen.findByRole("button", { name: "Roll" });
        const die = container.querySelector(".dice1")?.closest("button");

        await userEvent.click(die!);

        expect(
            await screen.findByRole("button", { name: "Create an account" }),
        ).toBeInTheDocument();
    });

    it("reads the locks again when a lock request fails", async () => {
        let startCalls = 0;
        const consoleError = vi
            .spyOn(console, "error")
            .mockImplementation(() => {});
        const { container } = renderApp("/game", {
            "GET /api/me": loggedIn(),
            "GET /gameapi/checkexistingprogress": jsonResponse({
                exists: false,
            }),
            "GET /gameapi/start": () => {
                startCalls += 1;
                return jsonResponse(
                    startGameResponse({
                        dice: [1, 2, 3, 4, 5],
                        locked:
                            startCalls === 1
                                ? [false, false, false, false, false]
                                : [false, true, false, false, false],
                    }),
                );
            },
            "POST /gameapi/lockdice/0": () => {
                throw new Error("offline");
            },
        });

        await screen.findByRole("button", { name: "Roll" });
        const die = container.querySelector(".dice1")?.closest("button");

        await userEvent.click(die!);

        await waitFor(() => expect(startCalls).toBe(2));
        await waitFor(() =>
            expect(container.querySelectorAll(".locked")).toHaveLength(1),
        );
        expect(consoleError).toHaveBeenCalledWith(
            "Error locking dice:",
            expect.objectContaining({ message: "offline" }),
        );
    });

    it("selects an item after rolling", async () => {
        const { fetchMock } = renderApp("/game", {
            "GET /api/me": loggedIn(),
            "GET /gameapi/checkexistingprogress": jsonResponse({
                exists: false,
            }),
            "GET /gameapi/start": jsonResponse(
                startGameResponse({ dice: [1, 1, 1, 1, 1] }),
            ),
            "POST /gameapi/rolldice": jsonResponse({
                success: true,
                values: [6, 6, 6, 6, 6],
            }),
            "POST /gameapi/selectitem/one": jsonResponse({
                success: true,
                score: 30,
                total: 30,
                subtotal: 30,
                gameover: false,
                roundnumber: 1,
            }),
        });

        await screen.findByRole("button", { name: "Roll" });
        await userEvent.click(screen.getByRole("button", { name: "Roll" }));
        await waitFor(() => expect(isDiceRolling()).toBe(false), {
            timeout: 3000,
        });

        await userEvent.click(
            screen.getAllByRole("button", { name: "select" })[0],
        );

        await waitFor(() =>
            expect(requestedPaths(fetchMock)).toContain(
                "/gameapi/selectitem/one",
            ),
        );
        await waitFor(() =>
            expect(screen.getAllByText("30").length).toBeGreaterThan(0),
        );
    });
});

describe("leaderboards", () => {
    it("shows the top scores and goes back", async () => {
        const { fetchMock } = renderApp("/leaderboard", {
            "GET /api/me": loggedOut(),
            "GET /api/leaderboard/topscores": jsonResponse({
                success: true,
                result: [
                    {
                        name: "alice",
                        score: 42,
                        time: "01-01-2026",
                    },
                    {
                        name: "bob",
                        score: 31,
                        time: "02-01-2026",
                    },
                ],
            }),
        });

        expect(await screen.findByText("Leaderboard")).toBeInTheDocument();
        expect(screen.getByText("alice")).toBeInTheDocument();
        expect(screen.getByText("42")).toBeInTheDocument();
        expect(screen.getByText("01-01-2026")).toBeInTheDocument();
        expect(screen.getByText("Date")).toBeInTheDocument();
        expect(requestedPaths(fetchMock)).toContain(
            "/api/leaderboard/topscores",
        );

        await userEvent.click(screen.getByRole("button", { name: "Back" }));

        expect(
            await screen.findByRole("button", { name: "Create an account" }),
        ).toBeInTheDocument();
    });

    it("filters the top scores by time window", async () => {
        const { fetchMock } = renderApp("/leaderboard", {
            "GET /api/me": loggedOut(),
            "GET /api/leaderboard/topscores": jsonResponse({
                success: true,
                result: [{ name: "alice", score: 42, time: "01-01-2026" }],
            }),
            "GET /api/leaderboard/topscores?period=week": jsonResponse({
                success: true,
                result: [{ name: "bob", score: 31, time: "02-01-2026" }],
            }),
        });

        expect(await screen.findByText("alice")).toBeInTheDocument();
        expect(
            screen.getByRole("combobox", { name: "Leaderboard period" }),
        ).toHaveValue("all");

        await userEvent.selectOptions(
            screen.getByRole("combobox", { name: "Leaderboard period" }),
            "week",
        );

        expect(await screen.findByText("bob")).toBeInTheDocument();
        expect(screen.queryByText("alice")).not.toBeInTheDocument();
        expect(
            screen.getByRole("combobox", { name: "Leaderboard period" }),
        ).toHaveValue("week");
        expect(requestedPaths(fetchMock)).toContain(
            "/api/leaderboard/topscores?period=week",
        );
    });

    it("opens the time window given in the url", async () => {
        const { fetchMock } = renderApp("/leaderboard?period=24h", {
            "GET /api/me": loggedOut(),
            "GET /api/leaderboard/topscores?period=24h": jsonResponse({
                success: true,
                result: [{ name: "carol", score: 12, time: "12-11-2026" }],
            }),
        });

        expect(await screen.findByText("carol")).toBeInTheDocument();
        expect(
            screen.getByRole("combobox", { name: "Leaderboard period" }),
        ).toHaveValue("24h");
        expect(requestedPaths(fetchMock)).toContain(
            "/api/leaderboard/topscores?period=24h",
        );
    });

    it("filters the leaderboard by user by time window", async () => {
        const { fetchMock } = renderApp("/leaderboard/users", {
            "GET /api/me": loggedIn(),
            "GET /gameapi/checkexistingprogress": jsonResponse({
                exists: false,
            }),
            "GET /api/leaderboard/userstats": jsonResponse({
                success: true,
                result: [{ name: "bob", score: 50, count: 3 }],
            }),
            "GET /api/leaderboard/userstats?period=month": jsonResponse({
                success: true,
                result: [{ name: "alice", score: 40, count: 2 }],
            }),
        });

        expect(await screen.findByText("bob")).toBeInTheDocument();

        await userEvent.selectOptions(
            screen.getByRole("combobox", { name: "Leaderboard period" }),
            "month",
        );

        expect(await screen.findByText("alice")).toBeInTheDocument();
        expect(screen.queryByText("bob")).not.toBeInTheDocument();
        expect(requestedPaths(fetchMock)).toContain(
            "/api/leaderboard/userstats?period=month",
        );
    });

    it("shows the leaderboard by user", async () => {
        const { fetchMock } = renderApp("/leaderboard/users", {
            "GET /api/me": loggedIn(),
            "GET /gameapi/checkexistingprogress": jsonResponse({
                exists: false,
            }),
            "GET /api/leaderboard/userstats": jsonResponse({
                success: true,
                result: [
                    {
                        name: "bob",
                        score: 50,
                        count: 3,
                    },
                ],
            }),
        });

        expect(await screen.findByText("Games")).toBeInTheDocument();
        expect(screen.getByText("bob")).toBeInTheDocument();
        expect(screen.getByText("50")).toBeInTheDocument();
        expect(screen.getByText("3")).toBeInTheDocument();
        expect(requestedPaths(fetchMock)).toContain(
            "/api/leaderboard/userstats",
        );
    });
});
