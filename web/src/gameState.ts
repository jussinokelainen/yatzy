// Values about the current game that live outside React state on purpose.
// They are shared by the App and the scoreboard, so they are kept in this
// module instead of being imported from App to avoid a circular import.

export const MAXROUND = 15;

let diceRolling = false;
let rollCountGlobal = 0;

export function isDiceRolling(): boolean {
    return diceRolling;
}

export function setDiceRolling(rolling: boolean): void {
    diceRolling = rolling;
}

export function getRollCountGlobal(): number {
    return rollCountGlobal;
}

export function setRollCountGlobal(count: number): void {
    rollCountGlobal = count;
}

export function incrementRollCountGlobal(): void {
    rollCountGlobal += 1;
}
