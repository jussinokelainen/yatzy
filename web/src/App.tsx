import "./App.css";
import { Button, Button2 } from "./buttons";
import { useState, useEffect, useRef } from "react";
import type { ReactNode } from "react";
import {
    Navigate,
    Route,
    Routes,
    useLocation,
    useNavigate,
    useSearchParams,
} from "react-router-dom";
import {
    leaderboardPeriods,
    loadLb,
    makePOSTrequest,
    makeGETrequest,
    parseLeaderboardPeriod,
} from "./requests";
import type { LeaderboardPeriod } from "./requests";
import { Scoreboard, getScores } from "./scoreboard";
import {
    incrementRollCountGlobal,
    isDiceRolling,
    setDiceRolling,
    setRollCountGlobal,
} from "./gameState";

// Fresh copies of the scoreboard state. React state is replaced
// instead of changed, so a new array is made every time.
const newScores = (): number[] => Array(15).fill(0);
const newClicked = (): boolean[] => Array(15).fill(false);

// Map to connect dice with their corresponding image names
const diceImages = new Map([
    [0, "dice0"],
    [1, "dice1"],
    [2, "dice2"],
    [3, "dice3"],
    [4, "dice4"],
    [5, "dice5"],
    [6, "dice6"],
]);

// Screens that only a logged in player whose account has been allowed
// may see are wrapped in this. When the player is not allowed to be
// there it shows a screen they are allowed to use instead. The server
// checks the same things on every request anyway, this only keeps the
// url in sync with what is shown on the screen.
function RequireAccount({
    loggedIn,
    allowed,
    children,
}: {
    loggedIn: boolean;
    allowed: boolean;
    children: ReactNode;
}) {
    if (!loggedIn) {
        return <Navigate to="/login" replace />;
    }
    if (!allowed) {
        return <Navigate to="/pending" replace />;
    }
    return <>{children}</>;
}

// The routes of the website:
//
//   /                   where the player is currently allowed to go
//   /login              log in or create an account
//   /pending            account created but not allowed to play yet
//   /menu               main menu of a logged in player
//   /leaderboard        top 20 results
//   /leaderboard/users  leaderboard grouped by player
//   /game               the game itself
//   /end                final score of a finished game
//
// Each of the screens is shown by the route matching the url,
// the handlers below move between the screens with navigate().
const App = () => {
    const navigate = useNavigate();
    // Which screen to show is decided by the url, so every screen
    // change is just a navigate() to the url of that screen
    const pathname = useLocation().pathname;
    const [searchParams, setSearchParams] = useSearchParams();
    // The leaderboard filter is kept in the url so the shown
    // leaderboard can be linked to and survives a refresh
    const leaderboardPeriod = parseLeaderboardPeriod(
        searchParams.get("period"),
    );

    const [name, setName] = useState("");
    const [allowed, setAllowed] = useState(false);
    // True while the login status is read on startup. Until that is
    // known the url does not mean anything yet, so nothing is routed.
    const [checkingSession, setCheckingSession] = useState(true);

    const [diceState, setDiceState] = useState([0, 0, 0, 0, 0]);
    const [lockState, setLockState] = useState([
        false,
        false,
        false,
        false,
        false,
    ]);
    // Dice that have a lock request travelling to the server. The
    // button only reacts to the answer of the server, so on a slow
    // connection it looks dead while a request is on its way and the
    // player presses it again. The second press would change the
    // server a second time while the screen only has room for one
    // change, so presses on a dice that is busy are dropped here.
    const lockInFlight = useRef([false, false, false, false, false]);
    const [lbScores, setLbScores] = useState([]);
    const [rollCount, setRollCount] = useState(0);
    const [total, setTotal] = useState(0);
    const [subtotal, setSubTotal] = useState(0);
    // Scores of the scoreboard cells and which of them are selected,
    const [scores, setScores] = useState<number[]>(newScores);
    const [clickedRows, setClickedRows] = useState<boolean[]>(newClicked);
    // False while the game is being read from the server, so that
    // /game does not flash an empty scoreboard for a moment
    const [gameLoaded, setGameLoaded] = useState(false);

    // Auth screen values
    const [authMode, setAuthMode] = useState<"login" | "register">("login");
    const [usernameInput, setUsernameInput] = useState("");
    const [passwordInput, setPasswordInput] = useState("");
    const [authError, setAuthError] = useState("");

    // Whether the logged in user has a game they can continue
    const [hasProgress, setHasProgress] = useState(false);

    // Check whether the request lost the login, for example
    // because the session expired, and go to the login screen if so
    async function handleAuthError(response: Response): Promise<boolean> {
        if (response.status === 401) {
            setName("");
            setAllowed(false);
            setHasProgress(false);
            resetClient();
            navigate("/login", { replace: true });
            return true;
        }
        return false;
    }

    // Reload the account of the logged in user. This does not navigate
    // anywhere, the guards of the screens decide where the player
    // belongs based on name and allowed.
    async function loadAccount() {
        const response = await makeGETrequest(`api/me`);
        if (!response.ok) {
            setName("");
            setAllowed(false);
            setHasProgress(false);
            return;
        }
        const me = await response.json();
        if (!me.logged_in) {
            setName("");
            setAllowed(false);
            setHasProgress(false);
            return;
        }

        setName(me.username);
        setAllowed(me.allowed);
        if (!me.allowed) {
            // The account has not been enabled yet
            return;
        }

        // Check whether the user has a game they can continue
        const progressResponse = await makeGETrequest(
            `gameapi/checkexistingprogress`,
        );
        if (await handleAuthError(progressResponse)) {
            return;
        }
        if (progressResponse.ok) {
            const progress = await progressResponse.json();
            setHasProgress(progress.exists);
        }
    }

    // useEffect that gets ran once when the website is first opened
    useEffect(() => {
        loadAccount()
            // The url only means something once it is known who is playing
            .finally(() => setCheckingSession(false));
    }, []);

    // Read the game whenever the url points at /game, so that
    // refreshing the page or opening the url directly continues
    // the game of the player instead of losing it
    useEffect(() => {
        if (checkingSession || !allowed || pathname !== "/game") {
            return;
        }
        // Only navigate from the catch if /game is still the screen
        // being shown, otherwise a slow failure would yank the player
        // away from wherever they went in the meantime
        let active = true;
        loadGame().catch(() => {
            if (active) {
                // The game could not be read, going back to the menu
                // gives the player a way to try again
                navigate("/menu", { replace: true });
            }
        });
        return () => {
            active = false;
        };
    }, [pathname, checkingSession, allowed]);

    // Read the final score whenever the url points at /end, which
    // keeps the end screen working after a refresh
    useEffect(() => {
        if (checkingSession || !allowed || pathname !== "/end") {
            return;
        }
        let cancelled = false;
        setTotal(0);
        getScores()
            .then((data) => {
                if (!cancelled) {
                    setTotal(data.total);
                }
            })
            .catch(() => {
                // There is no finished game to show, so there is
                // nothing to do on this screen
                if (!cancelled) {
                    navigate("/menu", { replace: true });
                }
            });
        return () => {
            cancelled = true;
        };
    }, [pathname, checkingSession, allowed]);

    // Read the leaderboard whenever the url points at one of the
    // leaderboard screens. The leaderboards are public, so unlike
    // the screens above they do not need a logged in player
    useEffect(() => {
        if (pathname !== "/leaderboard" && pathname !== "/leaderboard/users") {
            return;
        }
        // Drop the old rows so a different leaderboard does not
        // show the previous one while it loads
        setLbScores([]);
        loadLb(
            setLbScores,
            pathname === "/leaderboard/users" ? "user" : "name",
            leaderboardPeriod,
        );
    }, [pathname, leaderboardPeriod]);

    // Show another time window of the leaderboard
    function setLeaderboardPeriod(period: LeaderboardPeriod) {
        setSearchParams(period === "all" ? {} : { period }, { replace: true });
    }

    // Log in or create an account with the values typed
    // into the auth screen
    async function authSubmit() {
        setAuthError("");
        if (usernameInput == "" || passwordInput == "") {
            setAuthError("Username and password are required");
            return;
        }

        const response = await makePOSTrequest(`api/${authMode}`, {
            username: usernameInput,
            password: passwordInput,
        });
        if (!response.ok) {
            const data = await response.json().catch(() => ({}));
            setAuthError(data.error ?? "Something went wrong");
            return;
        }

        // Clean the password field, but keep the username
        setPasswordInput("");
        // Once this has filled in name and allowed, the guard of the
        // login screen sends the player to the screen they belong on
        await loadAccount();
    }

    // Reset client side game values when the player leaves the game
    function resetClient() {
        setLockState([false, false, false, false, false]);
        setDiceState([0, 0, 0, 0, 0]);
        setRollCount(0);
        setRollCountGlobal(0);
        setTotal(0);
        setSubTotal(0);
        setScores(newScores());
        setClickedRows(newClicked());
        setGameLoaded(false);
    }

    // Log the user out and show the login screen
    async function logout() {
        await makePOSTrequest("api/logout");
        resetClient();
        setName("");
        setAllowed(false);
        setHasProgress(false);
        navigate("/login", { replace: true });
    }

    // Read the game state of the logged in user, called by /game
    async function loadGame() {
        // Get game data from server, loads existing progress if it exists,
        // otherwise a new game is initialized. The player is identified by
        // the session cookie the server set when logging in.
        setGameLoaded(false);
        const response = await makeGETrequest(`gameapi/start`);
        if (await handleAuthError(response)) {
            return;
        }
        if (!response.ok) {
            throw new Error(`Server error: ${response.status}`);
        }
        const gameData = await response.json();
        // The whole scoreboard is read from this one answer, so the
        // cells do not have to ask for the scores again while they
        // are being rendered
        setScores(
            Array.isArray(gameData.scorearray)
                ? gameData.scorearray
                : newScores(),
        );
        setClickedRows(
            Array.isArray(gameData.clickedarray)
                ? gameData.clickedarray
                : newClicked(),
        );
        setDiceState(gameData.dice);
        setLockState(gameData.locked);
        setRollCount(gameData.roll_count);
        setTotal(gameData.total);
        setSubTotal(gameData.subtotal);
        setRollCountGlobal(gameData.roll_count);
        setGameLoaded(true);
    }

    // Start a new game, throwing away any ongoing one
    async function newGame() {
        await makePOSTrequest("gameapi/restart");
        // /game reads the fresh game when it is opened
        navigate("/game");
    }

    // Continue existing game
    async function continueGame() {
        navigate("/game");
    }

    // Go back to the main menu with a fresh game state
    async function backToMenu() {
        await makePOSTrequest("gameapi/restart");
        resetClient();
        // The ongoing game was thrown away, so there is nothing to continue
        setHasProgress(false);
        navigate("/menu");
    }

    // Read the lock states back from the server. Used when the answer
    // to a lock request never arrived: the request itself may still
    // have gone through, so guessing what happened would leave the
    // screen and the server showing different things.
    async function resyncLocks() {
        const response = await makeGETrequest(`gameapi/start`);
        if (!response.ok) {
            throw new Error(`Server error: ${response.status}`);
        }
        const data = await response.json();
        if (!Array.isArray(data.locked)) {
            throw new Error("No lock states in the answer");
        }
        setLockState(data.locked);
    }

    // Toggle the locking of a dice
    async function toggleLock(i: number) {
        if (diceState[i] == 0 || isDiceRolling()) {
            return;
        }
        // A press on a dice whose request is still travelling is
        // dropped: the answer of the first press is still on its way
        if (lockInFlight.current[i]) {
            return;
        }

        // The server is asked to set this exact state instead of
        // toggling, so this is only a guess about the screen: if it
        // turns out to be wrong, the answer of the server corrects it
        const wanted = !lockState[i];
        lockInFlight.current[i] = true;

        try {
            const response = await makePOSTrequest(`gameapi/lockdice/${i}`, {
                locked: wanted,
            });
            if (await handleAuthError(response)) {
                return;
            }
            const data = await response.json();
            // Only this dice is read from the answer, so that an answer
            // of a request for another dice can not be overwritten with
            // an older state
            if (typeof data.locked?.[i] === "boolean") {
                setLockState((prev) => {
                    const newLocks = [...prev];
                    newLocks[i] = data.locked[i];
                    return newLocks;
                });
            }
        } catch (error) {
            // The request itself failed, so it may never have reached
            // the server, or it may have gone through with the answer
            // lost on the way back. Ask the server what happened
            // instead of undoing the change blindly.
            console.error("Error locking dice:", error);
            try {
                await resyncLocks();
            } catch (syncError) {
                // Even reading the state failed, so fall back to undoing
                // the change: the screen then shows no lock at all and
                // the player can simply press the button again, which
                // sets the state on the server either way
                console.error("Error reading lock states:", syncError);
            }
        } finally {
            lockInFlight.current[i] = false;
        }
    }

    // Function used for visual client side dice rolling effect
    function simulateRollOnce() {
        const newValues = [...diceState];

        for (let i = 0; i < 5; i++) {
            if (!lockState[i]) {
                const newValue = Math.floor(Math.random() * 6) + 1;
                newValues[i] = newValue;
            }
        }
        setDiceState(newValues);
    }

    function start_rolling() {
        setDiceRolling(true);
    }

    function stop_rolling() {
        setDiceRolling(false);
    }

    // Function that rolls the dice with visual client side rolling and
    // then setting the values to ones rolled by the server
    async function rollDice() {
        // Check if any lock requests are pending, dont roll if so
        for (let lock in lockInFlight.current) {
            if (lockInFlight.current[lock]) {
                return;
            }
        }

        if (rollCount >= 3 || isDiceRolling()) {
            return;
        }

        const response = await makeGETrequest(`gameapi/rolldice`);
        if (await handleAuthError(response)) {
            return;
        }
        if (!response.ok) {
            throw new Error(`Server error: ${response.status}`);
        }
        const data = await response.json();

        start_rolling();

        simulateRollOnce();
        setTimeout(simulateRollOnce, 200);
        setTimeout(simulateRollOnce, 400);
        setTimeout(simulateRollOnce, 600);
        setTimeout(simulateRollOnce, 800);
        setTimeout(simulateRollOnce, 1000);

        setTimeout(() => {
            setDiceState(data.values);
        }, 1200);
        setTimeout(stop_rolling, 1400);

        setRollCount((prevCount) => prevCount + 1);
        incrementRollCountGlobal();
    }

    // Remember the score the server calculated for a scoreboard cell
    // that the player just selected, so the cell shows it and the
    // rest of the board reads the scores from here
    function markSelected(idx: number, score: number) {
        setScores((prev) => {
            const next = [...prev];
            next[idx] = score;
            return next;
        });
        setClickedRows((prev) => {
            const next = [...prev];
            next[idx] = true;
            return next;
        });
    }

    // Function that handles resetting client side game state
    // after selecting an item
    async function handleReset() {
        setLockState([false, false, false, false, false]);
        setDiceState([0, 0, 0, 0, 0]);
        setRollCount(0);
        setRollCountGlobal(0);
    }

    // The url does not mean anything until it is known who is
    // playing, so nothing is routed while the login is checked
    if (checkingSession) {
        // Checking the login status, nothing to show yet
        return <div></div>;
    }

    // Where the player is allowed to go from here
    const home = !name ? "/login" : !allowed ? "/pending" : "/menu";
    const loggedIn = name !== "";

    const authScreen = (
        <div className="gameover-table">
            <table className="gameover-table">
                <tbody>
                    <tr>
                        <td className="gameover-table">
                            <p className="gameover-text">
                                {authMode === "login"
                                    ? "Log in"
                                    : "Create account"}
                            </p>
                        </td>
                    </tr>
                    <tr>
                        <td className="gameover-table">
                            <input
                                value={usernameInput}
                                onChange={(e) =>
                                    setUsernameInput(e.target.value)
                                }
                                className="nameinput-box"
                                placeholder="Username"
                                autoComplete="username"
                            />
                        </td>
                    </tr>
                    <tr>
                        <td className="gameover-table">
                            <input
                                type="password"
                                value={passwordInput}
                                onChange={(e) =>
                                    setPasswordInput(e.target.value)
                                }
                                className="nameinput-box"
                                placeholder="Password"
                                autoComplete={
                                    authMode === "login"
                                        ? "current-password"
                                        : "new-password"
                                }
                                onKeyDown={(e) => {
                                    if (e.key === "Enter") {
                                        authSubmit();
                                    }
                                }}
                            />
                        </td>
                    </tr>
                    {authError !== "" ? (
                        <tr>
                            <td className="gameover-table">
                                <p className="auth-error">{authError}</p>
                            </td>
                        </tr>
                    ) : null}
                    <tr>
                        <td className="gameover-table">
                            <Button
                                handleClick={authSubmit}
                                text={
                                    authMode === "login"
                                        ? "Log in"
                                        : "Create account"
                                }
                                className="gameover-buttons"
                            />
                        </td>
                    </tr>
                    <tr>
                        <td className="gameover-table">
                            <Button
                                handleClick={() => {
                                    setAuthMode(
                                        authMode === "login"
                                            ? "register"
                                            : "login",
                                    );
                                    setAuthError("");
                                }}
                                text={
                                    authMode === "login"
                                        ? "Create an account"
                                        : "Log in instead"
                                }
                                className="gameover-buttons"
                            />
                        </td>
                    </tr>
                    <tr>
                        <td className="gameover-table">
                            <Button
                                handleClick={() => navigate("/leaderboard")}
                                text="Top 20 results"
                                className="gameover-buttons"
                            />
                        </td>
                    </tr>
                    <tr>
                        <td className="gameover-table">
                            <Button
                                handleClick={() =>
                                    navigate("/leaderboard/users")
                                }
                                text="Leaderboard by user"
                                className="gameover-buttons"
                            />
                        </td>
                    </tr>
                </tbody>
            </table>
        </div>
    );

    const pendingScreen = (
        <div className="gameover-table">
            <table className="gameover-table">
                <tbody>
                    <tr>
                        <td className="gameover-table">
                            <p className="gameover-text">Logged in as {name}</p>
                        </td>
                    </tr>
                    <tr>
                        <td className="gameover-table">
                            <p className="gameover-text">
                                Your account is currently disabled
                            </p>
                        </td>
                    </tr>
                    <tr>
                        <td className="gameover-table">
                            <p className="gameover-text">
                                Ask the admin to enable it
                            </p>
                        </td>
                    </tr>
                    <tr>
                        <td className="gameover-table">
                            <Button
                                handleClick={logout}
                                text="Log out"
                                className="gameover-buttons"
                            />
                        </td>
                    </tr>
                </tbody>
            </table>
        </div>
    );

    const menuScreen = (
        <div className="gameover-table">
            <table className="gameover-table">
                <tbody>
                    <tr>
                        <td className="gameover-table">
                            <p className="gameover-text">Logged in as {name}</p>
                        </td>
                    </tr>
                    <tr>
                        <td className="gameover-table">
                            <Button
                                handleClick={newGame}
                                text="New game"
                                className="gameover-buttons"
                            />
                        </td>
                    </tr>
                    {hasProgress ? (
                        <tr>
                            <td className="gameover-table">
                                <Button
                                    handleClick={continueGame}
                                    text="Continue game"
                                    className="gameover-buttons"
                                />
                            </td>
                        </tr>
                    ) : null}
                    <tr>
                        <td className="gameover-table">
                            <Button
                                handleClick={() => navigate("/leaderboard")}
                                text="Top 20 results"
                                className="gameover-buttons"
                            />
                        </td>
                    </tr>
                    <tr>
                        <td className="gameover-table">
                            <Button
                                handleClick={() =>
                                    navigate("/leaderboard/users")
                                }
                                text="Leaderboard by user"
                                className="gameover-buttons"
                            />
                        </td>
                    </tr>
                    <tr>
                        <td className="gameover-table">
                            <Button
                                handleClick={logout}
                                text="Log out"
                                className="gameover-buttons"
                            />
                        </td>
                    </tr>
                </tbody>
            </table>
        </div>
    );

    const showTotalGames = pathname === "/leaderboard/users";
    const lbWidth = 4;

    const leaderboardScreen = (
        <div>
            <table className="leaderboard-screen">
                <tbody>
                    <tr>
                        <th colSpan={lbWidth} className="leaderboard-screen">
                            <p className="gameover-text">Leaderboard</p>
                        </th>
                    </tr>
                    <tr>
                        <td colSpan={lbWidth} className="leaderboard-filters">
                            <div
                                className="leaderboard-filter-buttons"
                                role="group"
                                aria-label="Leaderboard period"
                            >
                                {leaderboardPeriods.map((option) => (
                                    <button
                                        key={option.value}
                                        type="button"
                                        className={
                                            option.value === leaderboardPeriod
                                                ? "leaderboard-filter leaderboard-filter-active"
                                                : "leaderboard-filter"
                                        }
                                        aria-pressed={
                                            option.value === leaderboardPeriod
                                        }
                                        onClick={() =>
                                            setLeaderboardPeriod(option.value)
                                        }
                                    >
                                        {option.label}
                                    </button>
                                ))}
                            </div>
                        </td>
                    </tr>
                    <tr>
                        <td className="leaderboard-table">
                            <p>Place</p>
                        </td>
                        <td className="leaderboard-table">
                            <p>Name</p>
                        </td>
                        <td className="leaderboard-table">
                            <p>Score</p>
                        </td>
                        {showTotalGames ? (
                            <td className="leaderboard-table">
                                <p>Games</p>
                            </td>
                        ) : (
                            <td className="leaderboard-table">
                                <p>Date</p>
                            </td>
                        )}
                    </tr>
                    {lbScores.map((score: any, index: number) => (
                        <tr key={index}>
                            <td className="leaderboard-table">{index + 1}.</td>
                            <td className="leaderboard-table">{score.name}</td>
                            <td className="leaderboard-table">{score.score}</td>
                            {showTotalGames ? (
                                <td className="leaderboard-table">
                                    {score.count}
                                </td>
                            ) : (
                                <td className="leaderboard-table">
                                    {score.time}
                                </td>
                            )}
                        </tr>
                    ))}
                    <tr>
                        <td colSpan={lbWidth} className="leaderboard-screen">
                            <Button
                                handleClick={() => navigate(home)}
                                text="Back"
                                className="gameover-buttons"
                            />
                        </td>
                    </tr>
                </tbody>
            </table>
        </div>
    );

    const gameScreen = (
        <div>
            <table className="scoreboard-table">
                <tbody>
                    <tr>
                        <td className="scoreboard-table">
                            <Scoreboard
                                name={name}
                                total={total}
                                subtotal={subtotal}
                                scores={scores}
                                clicked={clickedRows}
                                functions={{
                                    reset: handleReset,
                                    setTotal: setTotal,
                                    setSubTotal: setSubTotal,
                                    markSelected: markSelected,
                                }}
                            />

                            <Button
                                handleClick={backToMenu}
                                text="Restart game"
                                className="restart-container"
                            />
                        </td>
                        <td className="scoreboard-table">
                            <p className="gameover-text">{3 - rollCount}</p>
                            <Button
                                handleClick={rollDice}
                                text="Roll"
                                className="rollbtn-container"
                            />

                            {Array.from(diceState.entries()).map(
                                ([i, value]) => (
                                    <div className="dice-container" key={i}>
                                        {
                                            <Button2
                                                handleClick={async () =>
                                                    await toggleLock(i)
                                                }
                                                text={
                                                    <div
                                                        className={diceImages.get(
                                                            value,
                                                        )}
                                                    ></div>
                                                }
                                            />
                                        }
                                        <div
                                            className={
                                                lockState[i] ? "locked" : ""
                                            }
                                        />
                                    </div>
                                ),
                            )}
                        </td>
                    </tr>
                </tbody>
            </table>
        </div>
    );

    const endScreen = (
        <div>
            <table className="gameover-table">
                <tbody>
                    <tr>
                        <td className="gameover-table">
                            <p className="gameover-text">Game Over!</p>
                        </td>
                    </tr>
                    <tr>
                        <td className="gameover-table">
                            <p className="gameover-text">
                                Final score: {total}
                            </p>
                        </td>
                    </tr>
                    <tr></tr>
                    <tr>
                        <td className="gameover-table">
                            <Button
                                handleClick={backToMenu}
                                text="Main menu"
                                className="gameover-buttons"
                            />
                        </td>
                    </tr>
                </tbody>
            </table>
        </div>
    );

    return (
        <Routes>
            {/* The root of the site points at the screen the player
          is currently allowed to use */}
            <Route path="/" element={<Navigate to={home} replace />} />

            {/* A logged in player has no business on the login screen */}
            <Route
                path="/login"
                element={loggedIn ? <Navigate to={home} replace /> : authScreen}
            />

            {/* Accounts that have not been allowed yet wait here */}
            <Route
                path="/pending"
                element={
                    !loggedIn ? (
                        <Navigate to="/login" replace />
                    ) : allowed ? (
                        <Navigate to="/menu" replace />
                    ) : (
                        pendingScreen
                    )
                }
            />

            <Route
                path="/menu"
                element={
                    <RequireAccount loggedIn={loggedIn} allowed={allowed}>
                        {menuScreen}
                    </RequireAccount>
                }
            />

            {/* The leaderboards are public */}
            <Route path="/leaderboard" element={leaderboardScreen} />
            <Route path="/leaderboard/users" element={leaderboardScreen} />

            <Route
                path="/game"
                element={
                    <RequireAccount loggedIn={loggedIn} allowed={allowed}>
                        {gameLoaded ? gameScreen : <div></div>}
                    </RequireAccount>
                }
            />

            <Route
                path="/end"
                element={
                    <RequireAccount loggedIn={loggedIn} allowed={allowed}>
                        {endScreen}
                    </RequireAccount>
                }
            />

            {/* Unknown urls go back to the start */}
            <Route path="*" element={<Navigate to="/" replace />} />
        </Routes>
    );
};

export default App;
