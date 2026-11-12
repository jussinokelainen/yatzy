import { describe, expect, it, vi } from "vitest";

import {
    loadLb,
    makeGETrequest,
    makePOSTrequest,
    parseLeaderboardPeriod,
} from "./requests";
import { jsonResponse, mockFetch } from "./test/testUtils";

describe("makeGETrequest", () => {
    it("requests the api path with credentials and json headers", async () => {
        const response = jsonResponse({ ok: true });
        const fetchMock = mockFetch({ "GET /api/me": response });

        const result = await makeGETrequest("api/me");

        expect(result).toBe(response);
        expect(fetchMock).toHaveBeenCalledTimes(1);
        expect(fetchMock).toHaveBeenCalledWith("/api/me", {
            method: "GET",
            credentials: "include",
            headers: { "Content-Type": "application/json" },
        });
    });

});

describe("makePOSTrequest", () => {
    it("sends a json body", async () => {
        const response = jsonResponse({ success: true });
        const fetchMock = mockFetch({ "POST /api/login": response });

        const result = await makePOSTrequest("api/login", {
            username: "alice",
            password: "secret",
        });

        expect(result).toBe(response);
        expect(fetchMock).toHaveBeenCalledWith("/api/login", {
            method: "POST",
            credentials: "include",
            headers: { "Content-Type": "application/json" },
            body: JSON.stringify({ username: "alice", password: "secret" }),
        });
    });

    it("leaves the body undefined when none is given", async () => {
        const fetchMock = mockFetch({
            "POST /api/logout": jsonResponse({ success: true }),
        });

        await makePOSTrequest("api/logout");

        expect(fetchMock).toHaveBeenCalledWith("/api/logout", {
            method: "POST",
            credentials: "include",
            headers: { "Content-Type": "application/json" },
            body: undefined,
        });
    });

    it("serializes falsy bodies", async () => {
        const fetchMock = mockFetch({
            "POST /api/thing": jsonResponse({ success: true }),
        });

        await makePOSTrequest("api/thing", 0);

        expect(fetchMock).toHaveBeenCalledWith(
            "/api/thing",
            expect.objectContaining({ body: "0" }),
        );
    });
});

describe("loadLb", () => {
    it("loads the top scores leaderboard", async () => {
        const result = [
            { name: "alice", score: 42, time: "01-01-2026" },
        ];
        const fetchMock = mockFetch({
            "GET /api/leaderboard/topscores": jsonResponse({
                success: true,
                result,
            }),
        });
        const setlb = vi.fn();

        await loadLb(setlb, "name");

        expect(fetchMock).toHaveBeenCalledWith(
            "/api/leaderboard/topscores",
            expect.anything(),
        );
        expect(setlb).toHaveBeenCalledWith(result);
    });

    it("loads the user leaderboard", async () => {
        const result = [
            { name: "bob", score: 50, count: 3 },
        ];
        const fetchMock = mockFetch({
            "GET /api/leaderboard/userstats": jsonResponse({
                success: true,
                result,
            }),
        });
        const setlb = vi.fn();

        await loadLb(setlb, "user");

        expect(fetchMock).toHaveBeenCalledWith(
            "/api/leaderboard/userstats",
            expect.anything(),
        );
        expect(setlb).toHaveBeenCalledWith(result);
    });

    it("asks for the time window that was selected", async () => {
        const fetchMock = mockFetch({
            "GET /api/leaderboard/topscores?period=week": jsonResponse({
                success: true,
                result: [],
            }),
        });

        await loadLb(vi.fn(), "name", "week");

        expect(fetchMock).toHaveBeenCalledWith(
            "/api/leaderboard/topscores?period=week",
            expect.anything(),
        );
    });

    it("does not limit the request when all time is selected", async () => {
        const fetchMock = mockFetch({
            "GET /api/leaderboard/userstats": jsonResponse({
                success: true,
                result: [],
            }),
        });

        await loadLb(vi.fn(), "user", "all");

        expect(fetchMock).toHaveBeenCalledWith(
            "/api/leaderboard/userstats",
            expect.anything(),
        );
    });

    it("logs an unsuccessful answer without changing the rows", async () => {
        mockFetch({
            "GET /api/leaderboard/topscores": jsonResponse({
                success: false,
                error: "could not load top scores",
            }),
        });
        const setlb = vi.fn();
        const consoleError = vi
            .spyOn(console, "error")
            .mockImplementation(() => {});

        await loadLb(setlb, "name");

        expect(setlb).not.toHaveBeenCalled();
        expect(consoleError).toHaveBeenCalledWith(
            "Failed to load scores:",
            "could not load top scores",
        );
    });

    it("logs a server error", async () => {
        mockFetch({
            "GET /api/leaderboard/topscores": jsonResponse(
                { error: "nope" },
                500,
            ),
        });
        const setlb = vi.fn();
        const consoleError = vi
            .spyOn(console, "error")
            .mockImplementation(() => {});

        await loadLb(setlb, "name");

        expect(setlb).not.toHaveBeenCalled();
        expect(consoleError).toHaveBeenCalledWith(
            "Error fetching leaderboard:",
            expect.objectContaining({ message: "Server error: 500" }),
        );
    });

    it("logs a failed request", async () => {
        mockFetch({
            "GET /api/leaderboard/topscores": () => {
                throw new Error("offline");
            },
        });
        const setlb = vi.fn();
        const consoleError = vi
            .spyOn(console, "error")
            .mockImplementation(() => {});

        await loadLb(setlb, "name");

        expect(setlb).not.toHaveBeenCalled();
        expect(consoleError).toHaveBeenCalledWith(
            "Error fetching leaderboard:",
            expect.objectContaining({ message: "offline" }),
        );
    });

    it("requests nothing useful for an unknown leaderboard type", async () => {
        const fetchMock = mockFetch({
            "GET /": jsonResponse({ success: true, result: [] }),
        });
        const setlb = vi.fn();

        await loadLb(setlb, "unknown");

        expect(fetchMock).toHaveBeenCalledWith("/", expect.anything());
        expect(setlb).toHaveBeenCalledWith([]);
    });
});

describe("parseLeaderboardPeriod", () => {
    it("accepts the periods the leaderboard offers", () => {
        expect(parseLeaderboardPeriod("all")).toBe("all");
        expect(parseLeaderboardPeriod("month")).toBe("month");
        expect(parseLeaderboardPeriod("week")).toBe("week");
        expect(parseLeaderboardPeriod("24h")).toBe("24h");
    });

    it("falls back to all time for a missing or unknown value", () => {
        expect(parseLeaderboardPeriod(null)).toBe("all");
        expect(parseLeaderboardPeriod("year")).toBe("all");
    });
});
