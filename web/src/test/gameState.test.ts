import { beforeEach, describe, expect, it } from "vitest";

import {
    getRollCountGlobal,
    incrementRollCountGlobal,
    isDiceRolling,
    MAXROUND,
    setDiceRolling,
    setRollCountGlobal,
} from "../gameState";

beforeEach(() => {
    setDiceRolling(false);
    setRollCountGlobal(0);
});

describe("gameState", () => {
    it("has fifteen rounds", () => {
        expect(MAXROUND).toBe(15);
    });

    it("remembers whether the dice are rolling", () => {
        expect(isDiceRolling()).toBe(false);

        setDiceRolling(true);
        expect(isDiceRolling()).toBe(true);

        setDiceRolling(false);
        expect(isDiceRolling()).toBe(false);
    });

    it("tracks the global roll count", () => {
        expect(getRollCountGlobal()).toBe(0);

        setRollCountGlobal(2);
        expect(getRollCountGlobal()).toBe(2);

        incrementRollCountGlobal();
        expect(getRollCountGlobal()).toBe(3);
    });
});
