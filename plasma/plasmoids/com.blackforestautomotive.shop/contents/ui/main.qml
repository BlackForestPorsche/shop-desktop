pragma ComponentBehavior: Bound

import QtQuick
import QtQuick.Controls as QQC2
import QtQuick.Layouts
import org.kde.kirigami as Kirigami
import org.kde.plasma.components as PlasmaComponents
import org.kde.plasma.plasmoid
import org.kde.plasma.plasma5support as P5Support
import "ApiClient.js" as Api
import "SessionStore.js" as SessionStore

PlasmoidItem {
    id: root

    Plasmoid.configurationRequired: false
    Plasmoid.busy: busy
    toolTipMainText: Plasmoid.title
    toolTipSubText: statusLine
    toolTipTextFormat: Text.PlainText

    preferredRepresentation: fullRepresentation
    compactRepresentation: compactRep
    fullRepresentation: fullRep

    property bool busy: false
    property string statusLine: i18n("Black Forest Shop")
    property string errorText: ""
    property var session: null
    property var viewPayload: null
    property string lastStamp: ""
    property int commandCount: 0
    property bool sendingNote: false
    property string noteStatusText: ""
    property int noteClearToken: 0
    property var deskPeople: ["logan", "stephen", "steve", "carla", "john"]

    readonly property string viewId: plasmoid.configuration.viewId || "lot"
    readonly property int pollMs: Math.max(30, plasmoid.configuration.pollSeconds || 60) * 1000
    readonly property var people: [
        "logan", "stephen", "steve", "carla", "dwight", "viewer", "sue"
    ]
    readonly property bool isNotesView: viewId === "notes"
    readonly property bool canCreateNotes: {
        const role = session && session.role ? String(session.role).toLowerCase() : "";
        return role === "desk" || role === "bot";
    }

    function sessionHelper() {
        // Installed to ~/.local/bin by scripts/install-plasma-widget.sh
        return "blackforest-widget-session";
    }

    function setError(text) {
        errorText = text || "";
    }

    // op "clear": the session ran out. op "lock": somebody pressed Lock, so Tools
    // must ask for a PIN at its next start too.
    function clearSessionLocal(op) {
        session = null;
        viewPayload = null;
        lastStamp = "";
        noteStatusText = "";
        runHelper(op === "lock" ? "lock" : "clear", function (code) {
            if (code !== 0) {
                // Never log what the helper printed.
                console.warn("blackforest-widget-session failed (exit " + code + ")");
            }
        });
    }

    // Nothing secret may go into args: every account can read a command line.
    function runHelper(args, done) {
        // The number keeps two equal commands apart; the shell ignores it.
        commandCount += 1;
        executable.exec(sessionHelper() + " " + args + " # " + commandCount, done);
    }

    function loadSessionFromDisk() {
        runHelper("read", function (code, out) {
            const parsed = SessionStore.parseSessionJson(out);
            if (code === 0 && parsed && !SessionStore.isExpired(parsed, 0)) {
                applySession(parsed);
                return;
            }
            session = null;
            viewPayload = null;
            statusLine = i18n("Locked");
        });
    }

    // The helper prints an address that only this widget knows, and the session goes there.
    // `replaced` is the token that was renewed; without it, somebody entered a PIN.
    function saveSessionToDisk(next, replaced) {
        const payload = {
            unlock: !replaced,
            replaces: replaced || "",
            session: {
                token: next.token,
                expiresAt: next.expiresAt,
                person: next.person,
                role: next.role || "",
                loginAt: next.loginAt || new Date().toISOString()
            }
        };
        runHelper("receive", function (code, out) {
            Api.sendToHelper(out, payload).then(function (res) {
                if (res.status === 409) {
                    // Locked, or somebody else signed in, during the renewal.
                    endToken(next.token);
                    if (session && session.token === next.token) {
                        loadSessionFromDisk();
                    }
                    return;
                }
                if (res.status === 200 && !session) {
                    // Lock was pressed here while the file was being written.
                    endToken(next.token);
                    runHelper("lock");
                    return;
                }
                if (res.status !== 200) {
                    throw new Error("HTTP " + res.status);
                }
            }).catch(function (err) {
                // Keep the in-memory session for this widget only. Never log the token.
                console.warn("The shop session could not be saved: " + err.message);
            });
        });
    }

    function endToken(token) {
        Api.logout(token).catch(function () {
            // This computer has dropped it either way.
        });
    }

    function applySession(next) {
        session = next;
        statusLine = next && next.person
            ? i18n("Signed in as %1", next.person)
            : i18n("Locked");
        if (next) {
            loadDeskPeople();
            refreshView();
        }
    }

    function handleAuthFailure(res) {
        if (!res) {
            setError(i18n("Couldn't reach the shop."));
            return;
        }
        if (res.status === 401) {
            clearSessionLocal();
            setError(i18n("Session expired. Unlock again."));
            return;
        }
        if (res.status === 403 && res.body && res.body.error === "pin_change_required") {
            setError(i18n("This person must set a PIN on the shop site first."));
            return;
        }
        if (res.status === 403) {
            setError(i18n("This view isn't available for your role."));
            return;
        }
        if (res.status === 429) {
            const wait = res.retryAfter ? i18n(" Try again in %1 seconds.", res.retryAfter) : "";
            setError(i18n("Too many tries.") + wait);
            return;
        }
        if (res.status === 404) {
            setError(i18n("Unknown view. Pick another in widget settings."));
            return;
        }
        setError(i18n("Shop answered %1.", String(res.status)));
    }

    function noteErrorMessage(res) {
        if (!res) {
            return i18n("Couldn't reach the shop.");
        }
        const code = res.body && res.body.error ? res.body.error : "";
        if (res.status === 401) {
            return i18n("Session expired. Unlock again.");
        }
        if (res.status === 403 && code === "pin_change_required") {
            return i18n("This person must set a PIN on the shop site first.");
        }
        if (res.status === 403) {
            return i18n("Your role can't leave notes.");
        }
        if (res.status === 400 && code === "bad_text") {
            return i18n("Note text is empty or too long (max 2000 characters).");
        }
        if (res.status === 400 && code === "bad_recipient") {
            return i18n("Pick a desk person to leave the note for.");
        }
        if (res.status === 429) {
            const wait = res.retryAfter || "60";
            return i18n("Too many notes. Try again in %1 seconds.", wait);
        }
        return i18n("Couldn't send the note (%1).", String(res.status));
    }

    function loadDeskPeople() {
        if (!session || !session.token) {
            return;
        }
        Api.listPeople(session.token).then(function (res) {
            if (res.status !== 200 || !res.body) {
                return;
            }
            var list = null;
            if (Array.isArray(res.body)) {
                list = res.body;
            } else if (Array.isArray(res.body.people)) {
                list = res.body.people;
            } else if (Array.isArray(res.body.items)) {
                list = res.body.items;
            }
            if (!list || !list.length) {
                return;
            }
            var ids = [];
            for (var i = 0; i < list.length; i++) {
                var row = list[i];
                var id = typeof row === "string" ? row : (row && (row.id || row.person || row.name));
                id = Api.normalizePerson(id);
                if (id && ids.indexOf(id) < 0) {
                    ids.push(id);
                }
            }
            if (ids.length) {
                deskPeople = ids;
            }
        }).catch(function () {
            // Keep DEFAULT_DESK_PEOPLE fallback.
        });
    }

    function sendNote(recipient, text) {
        if (!session || !session.token || sendingNote) {
            return;
        }
        const trimmed = String(text || "").trim();
        if (!trimmed) {
            setError(i18n("Write a short note first."));
            return;
        }
        if (!canCreateNotes) {
            setError(i18n("Your role can't leave notes."));
            return;
        }
        sendingNote = true;
        noteStatusText = "";
        setError("");
        maybeRefreshToken().then(function () {
            if (!session || !session.token) {
                sendingNote = false;
                return;
            }
            return Api.createNote(session.token, recipient, trimmed).then(function (res) {
                sendingNote = false;
                if (res.status !== 200 && res.status !== 201) {
                    if (res.status === 401) {
                        clearSessionLocal();
                    }
                    setError(noteErrorMessage(res));
                    return;
                }
                noteClearToken += 1;
                const who = res.body && res.body.recipient ? res.body.recipient : recipient;
                noteStatusText = i18n("Left a note for %1.", who);
                refreshView();
            });
        }).catch(function (err) {
            sendingNote = false;
            setError(err.message || i18n("Couldn't send the note."));
        });
    }

    function login(person, pin) {
        if (busy) {
            return;
        }
        busy = true;
        setError("");
        Api.login(person, pin).then(function (res) {
            busy = false;
            if (res.status !== 200 || !res.body || !res.body.token) {
                if (res.status === 401) {
                    setError(i18n("Wrong person or PIN."));
                    return;
                }
                handleAuthFailure(res);
                return;
            }
            const next = {
                token: res.body.token,
                expiresAt: res.body.expiresAt,
                person: res.body.person,
                role: res.body.role,
                loginAt: new Date().toISOString()
            };
            applySession(next);
            saveSessionToDisk(next);
        }).catch(function (err) {
            busy = false;
            setError(err.message || i18n("Login failed."));
        });
    }

    // Lock here first; the shop hears about it afterwards.
    function logout() {
        const token = session ? session.token : "";
        clearSessionLocal("lock");
        statusLine = i18n("Locked");
        setError("");
        if (token) {
            endToken(token);
        }
    }

    function maybeRefreshToken() {
        if (!SessionStore.shouldRefresh(session)) {
            return Promise.resolve(false);
        }
        const sent = session;
        return Api.refresh(sent.token).then(function (res) {
            const renewed = res.status === 200 && res.body && res.body.token;
            if (!session || session.token !== sent.token) {
                // Locked, or somebody else signed in, while the shop answered.
                if (renewed) {
                    endToken(res.body.token);
                }
                return false;
            }
            if (!renewed) {
                if (res.status === 401) {
                    clearSessionLocal();
                }
                return false;
            }
            const next = {
                token: res.body.token,
                expiresAt: res.body.expiresAt,
                person: res.body.person || sent.person,
                role: res.body.role || sent.role,
                loginAt: sent.loginAt || new Date().toISOString()
            };
            session = next;
            saveSessionToDisk(next, sent.token);
            return true;
        }).catch(function () {
            return false;
        });
    }

    function refreshView() {
        if (!session || !session.token) {
            return;
        }
        busy = true;
        setError("");
        maybeRefreshToken().then(function () {
            if (!session || !session.token) {
                busy = false;
                return;
            }
            const token = session.token;
            return Api.fetchView(token, viewId).then(function (res) {
                busy = false;
                if (!session || session.token !== token) {
                    // Locked meanwhile: do not bring the view back.
                    return;
                }
                if (res.status !== 200 || !res.body) {
                    handleAuthFailure(res);
                    return;
                }
                viewPayload = res.body;
                lastStamp = res.body.stamp || "";
                statusLine = (res.body.title || viewId)
                    + (res.body.summary ? " · " + res.body.summary : "");
            });
        }).catch(function (err) {
            busy = false;
            setError(err.message || i18n("Couldn't load this view."));
        });
    }

    function openShop() {
        executable.exec("blackforest-tools || xdg-open https://shop.blackforestautomotive.com");
    }

    P5Support.DataSource {
        id: executable
        engine: "executable"
        connectedSources: []
        property var callbacks: ({})
        onNewData: function (source, data) {
            disconnectSource(source);
            const done = callbacks[source];
            delete callbacks[source];
            if (done) {
                done(data["exit code"], data["stdout"] || "");
            }
        }

        function exec(cmd, done) {
            if (done) {
                callbacks[cmd] = done;
            }
            connectSource(cmd);
        }
    }

    Timer {
        id: pollTimer
        interval: root.pollMs
        repeat: true
        running: !!root.session
        onTriggered: root.refreshView()
    }

    Component.onCompleted: loadSessionFromDisk()

    onViewIdChanged: {
        noteStatusText = "";
        if (session) {
            if (isNotesView) {
                loadDeskPeople();
            }
            refreshView();
        }
    }

    Component {
        id: compactRep
        PlasmaComponents.ToolButton {
            icon.name: "view-calendar-agenda"
            text: root.viewPayload && root.viewPayload.summary
                // A button has no textFormat, so take away what makes a text a formatted one.
                ? String(root.viewPayload.summary).replace(/[<>]/g, "")
                : (root.session ? root.viewId : i18n("Unlock"))
            onClicked: root.expanded = !root.expanded
        }
    }

    Component {
        id: fullRep
        ColumnLayout {
            anchors.fill: parent
            spacing: Kirigami.Units.smallSpacing
            Layout.minimumWidth: Kirigami.Units.gridUnit * 16
            Layout.minimumHeight: Kirigami.Units.gridUnit * 18
            Layout.preferredWidth: Kirigami.Units.gridUnit * 20
            Layout.preferredHeight: Kirigami.Units.gridUnit * 24

            RowLayout {
                Layout.fillWidth: true
                Kirigami.Heading {
                    textFormat: Text.PlainText
                    level: 3
                    text: root.viewPayload && root.viewPayload.title
                        ? root.viewPayload.title
                        : i18n("Black Forest Shop")
                    Layout.fillWidth: true
                    elide: Text.ElideRight
                }
                PlasmaComponents.ToolButton {
                    icon.name: "view-refresh"
                    enabled: !!root.session && !root.busy
                    onClicked: root.refreshView()
                    PlasmaComponents.ToolTip {
                        text: i18n("Refresh")
                    }
                }
                PlasmaComponents.ToolButton {
                    icon.name: "internet-web-browser"
                    onClicked: root.openShop()
                    PlasmaComponents.ToolTip {
                        text: i18n("Open shop tools")
                    }
                }
                PlasmaComponents.ToolButton {
                    icon.name: "system-lock-screen"
                    visible: !!root.session
                    onClicked: root.logout()
                    PlasmaComponents.ToolTip {
                        text: i18n("Lock widgets")
                    }
                }
            }

            PlasmaComponents.Label {
                textFormat: Text.PlainText
                Layout.fillWidth: true
                text: root.statusLine
                opacity: 0.8
                wrapMode: Text.WordWrap
            }

            PlasmaComponents.Label {
                textFormat: Text.PlainText
                Layout.fillWidth: true
                visible: root.errorText.length > 0
                text: root.errorText
                color: Kirigami.Theme.negativeTextColor
                wrapMode: Text.WordWrap
            }

            ColumnLayout {
                Layout.fillWidth: true
                visible: !root.session
                spacing: Kirigami.Units.smallSpacing

                PlasmaComponents.Label {
                    textFormat: Text.PlainText
                    Layout.fillWidth: true
                    wrapMode: Text.WordWrap
                    text: i18n("Unlock with your shop person and PIN. This session is shared by every Black Forest Shop widget on this computer.")
                }

                QQC2.ComboBox {
                    id: personBox
                    Layout.fillWidth: true
                    model: root.people
                }

                QQC2.TextField {
                    id: pinField
                    Layout.fillWidth: true
                    placeholderText: i18n("PIN")
                    echoMode: TextInput.Password
                    inputMethodHints: Qt.ImhDigitsOnly | Qt.ImhSensitiveData | Qt.ImhHiddenText
                    onAccepted: unlockButton.clicked()
                }

                PlasmaComponents.Button {
                    id: unlockButton
                    Layout.fillWidth: true
                    text: root.busy ? i18n("Checking…") : i18n("Unlock")
                    enabled: !root.busy && pinField.text.length > 0
                    onClicked: {
                        const person = personBox.currentText;
                        const pin = pinField.text;
                        pinField.text = "";
                        root.login(person, pin);
                    }
                }
            }

            PlasmaComponents.Label {
                textFormat: Text.PlainText
                Layout.fillWidth: true
                visible: !!root.session && !!root.viewPayload && !!root.viewPayload.summary
                text: root.viewPayload ? (root.viewPayload.summary || "") : ""
                font.bold: true
            }

            ColumnLayout {
                id: notesCompose
                Layout.fillWidth: true
                visible: !!root.session && root.isNotesView
                spacing: Kirigami.Units.smallSpacing

                PlasmaComponents.Label {
                    textFormat: Text.PlainText
                    Layout.fillWidth: true
                    visible: !root.canCreateNotes
                    wrapMode: Text.WordWrap
                    text: i18n("This unlock can read notes. Desk or bot can leave a note for someone.")
                    opacity: 0.8
                }

                PlasmaComponents.Label {
                    textFormat: Text.PlainText
                    Layout.fillWidth: true
                    visible: root.canCreateNotes
                    text: i18n("Leave a note for")
                }

                QQC2.ComboBox {
                    id: recipientBox
                    Layout.fillWidth: true
                    visible: root.canCreateNotes
                    model: root.deskPeople
                    enabled: !root.sendingNote
                    Component.onCompleted: {
                        const me = root.session && root.session.person
                            ? String(root.session.person).toLowerCase()
                            : "";
                        const idx = model.indexOf(me);
                        currentIndex = idx >= 0 ? idx : 0;
                    }
                }

                QQC2.TextArea {
                    id: noteField
                    Layout.fillWidth: true
                    Layout.preferredHeight: Kirigami.Units.gridUnit * 4
                    visible: root.canCreateNotes
                    wrapMode: TextEdit.Wrap
                    placeholderText: i18n("Keys are on the bench…")
                    enabled: !root.sendingNote

                    Connections {
                        target: root
                        function onNoteClearTokenChanged() {
                            noteField.text = "";
                        }
                    }
                }

                PlasmaComponents.Button {
                    id: sendNoteButton
                    Layout.fillWidth: true
                    visible: root.canCreateNotes
                    text: root.sendingNote ? i18n("Sending…") : i18n("Send note")
                    enabled: !root.sendingNote && !root.busy && noteField.text.trim().length > 0
                    onClicked: root.sendNote(recipientBox.currentText, noteField.text)
                }

                PlasmaComponents.Label {
                    textFormat: Text.PlainText
                    Layout.fillWidth: true
                    visible: root.noteStatusText.length > 0
                    text: root.noteStatusText
                    wrapMode: Text.WordWrap
                    color: Kirigami.Theme.positiveTextColor
                }
            }

            ListView {
                id: list
                Layout.fillWidth: true
                Layout.fillHeight: true
                visible: !!root.session
                clip: true
                model: root.viewPayload && root.viewPayload.items ? root.viewPayload.items : []
                spacing: Kirigami.Units.smallSpacing

                delegate: ColumnLayout {
                    required property var modelData
                    width: list.width
                    spacing: 0

                    PlasmaComponents.Label {
                        textFormat: Text.PlainText
                        Layout.fillWidth: true
                        text: modelData.label || ""
                        font.bold: true
                        elide: Text.ElideRight
                    }
                    PlasmaComponents.Label {
                        textFormat: Text.PlainText
                        Layout.fillWidth: true
                        text: modelData.detail || ""
                        opacity: 0.9
                        wrapMode: Text.WordWrap
                    }
                    PlasmaComponents.Label {
                        textFormat: Text.PlainText
                        Layout.fillWidth: true
                        text: modelData.meta || ""
                        opacity: 0.7
                        wrapMode: Text.WordWrap
                        font.pointSize: Kirigami.Theme.smallFont.pointSize
                    }
                    Rectangle {
                        Layout.fillWidth: true
                        Layout.topMargin: Kirigami.Units.smallSpacing
                        height: 1
                        color: Kirigami.Theme.disabledTextColor
                        opacity: 0.25
                    }
                }

                PlasmaComponents.Label {
                    textFormat: Text.PlainText
                    anchors.centerIn: parent
                    visible: list.count === 0 && !!root.session && !root.busy && !root.errorText
                    text: i18n("Nothing to show.")
                    opacity: 0.7
                }
            }

            PlasmaComponents.Label {
                textFormat: Text.PlainText
                Layout.fillWidth: true
                visible: !!root.session
                text: i18n("View: %1 · Configure widget to change", root.viewId)
                opacity: 0.6
                font.pointSize: Kirigami.Theme.smallFont.pointSize
            }
        }
    }
}
