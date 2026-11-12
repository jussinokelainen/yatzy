import { render, screen, waitFor } from "@testing-library/react";
import userEvent from "@testing-library/user-event";
import type { ComponentProps } from "react";
import { MemoryRouter, useLocation } from "react-router-dom";
import { beforeEach, describe, expect, it, vi } from "vitest";

import { makeGETrequest, makePOSTrequest } from "./requests";
import { getScores, Scoreboard } from "./scoreboard";
import {
    setDiceRolling,
    setRollCountGlobal,
} from "./gameState";
import { jsonResponse } from "./test/testUtils";

vi.mock("./requests", () => ({
    makeGETrequest: vi.fn(),
    makePOSTrequest: vi.fn(),
}));

const getRequest = vi.mocked(makeGETrequest);
const postRequest = vi.mocked(makePOSTrequest);

type ScoreboardProps = ComponentProps<typeof Scoreboard>;

function props(overrides: Partial<ScoreboardProps> = {}): ScoreboardProps {
    return {
        name: "alice",
        total: 0,
        subtotal: 0,
        scores: Array(15).fill(0),
        clicked: Array(15).fill(false),
        functions: {
            reset: vi.fn(),
            setTotal: vi.fn(),
            setSubTotal: vi.fn(),
            markSelected: vi.fn(),
        },
        ...overrides,
    };
}

function LocationLabel() {
    return <span data-testid="location">{useLocation().pathname}</span>;
}

function renderScoreboard(overrides: Partial<ScoreboardProps> = {}) {
    const scoreboardProps = props(overrides);
    render(
        <MemoryRouter initialEntries={["/game"]}>
            <Scoreboard {...scoreboardProps} />
            <LocationLabel />
        </MemoryRouter>,
    );
    return scoreboardProps;
}

beforeEach(() => {
    vi.resetAllMocks();
    setDiceRolling(false);
    setRollCountGlobal(0);
});

describe("Scoreboard", () => {
    it("renders all fifteen selectable cells", () => {
        renderScoreboard();

        expect(
            screen.getAllByRole("button", { name: "select" }),
        ).toHaveLength(15);
        expect(screen.getByText("alice")).toBeInTheDocument();
        expect(screen.getByText("Bonus: 0")).toBeInTheDocument();
        expect(screen.getByText("Total: 0")).toBeInTheDocument();
    });

    it("shows the player and totals", () => {
        renderScoreboard({ name: "bob", total: 123, subtotal: 62 });

        expect(screen.getByText("bob")).toBeInTheDocument();
        expect(screen.getByText("123")).toBeInTheDocument();
        expect(screen.getByText("Total: 62")).toBeInTheDocument();
        expect(screen.getByText("Bonus: 0")).toBeInTheDocument();
    });

    it("shows the upper section bonus at the threshold", () => {
        renderScoreboard({ subtotal: 63 });

        expect(screen.getByText("Bonus: 50")).toBeInTheDocument();
    });

    it("shows the score of a cell that has already been selected", () => {
        renderScoreboard({
            scores: [3, 6, 9, 12, 15, 18, 21, 24, 27, 30, 33, 36, 39, 42, 50],
            clicked: Array(15).fill(true),
        });

        expect(
            screen.queryAllByRole("button", { name: "select" }),
        ).toHaveLength(0);
        expect(screen.getByText("50")).toBeInTheDocument();
        expect(screen.getByText("42")).toBeInTheDocument();
    });
});

describe("getScores", () => {
    it("returns the stats of the game", async () => {
        const data = {
            success: true,
            scorearray: Array(15).fill(1),
            total: 42,
            subtotal: 20,
        };
        getRequest.mockResolvedValueOnce(jsonResponse(data));

        await expect(getScores()).resolves.toEqual(data);
        expect(getRequest).toHaveBeenCalledWith("gameapi/getgamestats");
    });

    it("throws on a server error", async () => {
        getRequest.mockResolvedValueOnce(jsonResponse({}, 500));

        await expect(getScores()).rejects.toThrow("Server error: 500");
    });
});

describe("selecting a scoreboard item", () => {
    it("saves the item and updates the totals", async () => {
        setRollCountGlobal(1);
        postRequest.mockResolvedValueOnce(
            jsonResponse({
                success: true,
                score: 7,
                total: 20,
                subtotal: 10,
                gameover: false,
                roundnumber: 5,
            }),
        );
        const scoreboardProps = renderScoreboard();

        await userEvent.click(
            screen.getAllByRole("button", { name: "select" })[0],
        );

        await waitFor(() =>
            expect(postRequest).toHaveBeenCalledWith(
                "gameapi/selectitem/one",
            ),
        );
        expect(scoreboardProps.functions.markSelected).toHaveBeenCalledWith(
            0,
            7,
        );
        expect(scoreboardProps.functions.setTotal).toHaveBeenCalledWith(20);
        expect(scoreboardProps.functions.setSubTotal).toHaveBeenCalledWith(10);
        expect(scoreboardProps.functions.reset).toHaveBeenCalledTimes(1);
        expect(screen.getByTestId("location")).toHaveTextContent("/game");
    });

    it("maps every cell to its item and score index", async () => {
        setRollCountGlobal(1);
        const items: [string, number][] = [
            ["one", 0],
            ["two", 1],
            ["three", 2],
            ["four", 3],
            ["five", 4],
            ["six", 5],
            ["pair", 6],
            ["doublepair", 7],
            ["triples", 8],
            ["quadruples", 9],
            ["smallstraight", 10],
            ["bigstraight", 11],
            ["fullhouse", 12],
            ["mixed", 13],
            ["quintuples", 14],
        ];
        // A fresh response is made for every call, the body can only be read once
        postRequest.mockImplementation(async () =>
            jsonResponse({
                score: 1,
                total: 2,
                subtotal: 3,
                roundnumber: 5,
            }),
        );
        const scoreboardProps = renderScoreboard();
        const buttons = screen.getAllByRole("button", { name: "select" });

        for (const [index, [item]] of items.entries()) {
            await userEvent.click(buttons[index]);
            await waitFor(() => {
                expect(postRequest).toHaveBeenCalledWith(
                    `gameapi/selectitem/${item}`,
                );
                expect(
                    scoreboardProps.functions.markSelected,
                ).toHaveBeenLastCalledWith(index, 1);
            });
        }

        expect(scoreboardProps.functions.markSelected).toHaveBeenCalledTimes(15);
    });

    it("does nothing before the dice have been rolled", async () => {
        setRollCountGlobal(0);
        const scoreboardProps = renderScoreboard();

        await userEvent.click(
            screen.getAllByRole("button", { name: "select" })[0],
        );

        expect(postRequest).not.toHaveBeenCalled();
        expect(scoreboardProps.functions.markSelected).not.toHaveBeenCalled();
    });

    it("does nothing while the dice are rolling", async () => {
        setRollCountGlobal(1);
        setDiceRolling(true);
        renderScoreboard();

        await userEvent.click(
            screen.getAllByRole("button", { name: "select" })[0],
        );

        expect(postRequest).not.toHaveBeenCalled();
    });

    it("leaves the board alone when the server rejects the selection", async () => {
        setRollCountGlobal(1);
        postRequest.mockResolvedValueOnce(
            jsonResponse({ error: "item already selected" }, 400),
        );
        const consoleError = vi
            .spyOn(console, "error")
            .mockImplementation(() => {});
        const scoreboardProps = renderScoreboard();

        await userEvent.click(
            screen.getAllByRole("button", { name: "select" })[0],
        );

        await waitFor(() =>
            expect(consoleError).toHaveBeenCalledWith(
                "Error selecting one: 400",
            ),
        );
        expect(scoreboardProps.functions.markSelected).not.toHaveBeenCalled();
        expect(scoreboardProps.functions.setTotal).not.toHaveBeenCalled();
        expect(scoreboardProps.functions.reset).not.toHaveBeenCalled();
    });

    it("goes to the end screen after the last item", async () => {
        setRollCountGlobal(1);
        postRequest.mockResolvedValueOnce(
            jsonResponse({
                score: 50,
                total: 250,
                subtotal: 80,
                roundnumber: 15,
            }),
        );
        renderScoreboard();

        await userEvent.click(
            screen.getAllByRole("button", { name: "select" })[0],
        );

        await waitFor(() =>
            expect(screen.getByTestId("location")).toHaveTextContent("/end"),
        );
    });
});
