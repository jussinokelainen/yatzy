// Time windows the leaderboards can be filtered by
export type LeaderboardPeriod = "all" | "month" | "week" | "24h";

export const leaderboardPeriods: ReadonlyArray<{
    value: LeaderboardPeriod;
    label: string;
}> = [
    { value: "all", label: "All time" },
    { value: "month", label: "Last month" },
    { value: "week", label: "Last week" },
    { value: "24h", label: "Last 24H" },
];

// Reads the period from the url, falling back to all time
export function parseLeaderboardPeriod(
    value: string | null,
): LeaderboardPeriod {
    return (
        leaderboardPeriods.find((period) => period.value === value)?.value ??
        "all"
    );
}

// Load leaderboard
export async function loadLb(
    setlb: Function,
    type: string,
    period: LeaderboardPeriod = "all",
) {
    let apiUrl = ``;
    if (type === "name") {
        apiUrl = `api/leaderboard/topscores`;
    }
    if (type === "user") {
        apiUrl = `api/leaderboard/userstats`;
    }
    // The server treats a missing period as all time
    if (apiUrl !== "" && period !== "all") {
        apiUrl = `${apiUrl}?period=${period}`;
    }
    try {
        const response = await makeGETrequest(apiUrl);
        if (!response.ok) {
            throw new Error(`Server error: ${response.status}`);
        }

        const data = await response.json();

        if (data.success) {
            setlb(data.result);
        } else {
            console.error("Failed to load scores:", data.error);
        }
    } catch (error) {
        console.error("Error fetching leaderboard:", error);
    }
}

// Function to make sending POST requests simpler
export async function makePOSTrequest(url: string, body?: any) {
    const fullUrl = `/${url}`;
    const response = await fetch(fullUrl, {
        method: "POST",
        // Cookies are needed to identify the player
        credentials: "include",
        headers: { "Content-Type": "application/json" },
        body: body === undefined ? undefined : JSON.stringify(body),
    });

    return response;
}

// Function to make sending GET requests simpler
export async function makeGETrequest(url: string) {
    const fullUrl = `/${url}`;
    const response = await fetch(fullUrl, {
        method: "GET",
        // Cookies are needed to identify the player
        credentials: "include",
        headers: { "Content-Type": "application/json" },
    });

    return response;
}
