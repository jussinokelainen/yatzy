import { render, screen } from "@testing-library/react";
import userEvent from "@testing-library/user-event";
import { describe, expect, it, vi } from "vitest";

import { Button, Button2 } from "../buttons";

describe("Button", () => {
    it("renders its text and class", () => {
        render(
            <Button
                handleClick={vi.fn()}
                text="New game"
                className="menu-button"
            />,
        );

        const button = screen.getByRole("button", { name: "New game" });

        expect(button).toHaveClass("menu-button");
    });

    it("calls the click handler", async () => {
        const handleClick = vi.fn();
        render(
            <Button
                handleClick={handleClick}
                text="Log out"
                className="menu-button"
            />,
        );

        await userEvent.click(screen.getByRole("button", { name: "Log out" }));

        expect(handleClick).toHaveBeenCalledTimes(1);
    });
});

describe("Button2", () => {
    it("renders arbitrary content and a fixed class", () => {
        render(
            <Button2
                handleClick={vi.fn()}
                text={<span data-testid="die">six</span>}
            />,
        );

        const button = screen.getByRole("button");

        expect(button).toHaveClass("button2-container");
        expect(screen.getByTestId("die")).toHaveTextContent("six");
    });

    it("calls the click handler", async () => {
        const handleClick = vi.fn();
        render(<Button2 handleClick={handleClick} text="roll" />);

        await userEvent.click(screen.getByRole("button", { name: "roll" }));

        expect(handleClick).toHaveBeenCalledTimes(1);
    });
});
