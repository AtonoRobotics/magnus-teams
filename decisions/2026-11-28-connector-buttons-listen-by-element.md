# An app's buttons are wired by element, once, wherever they are

Disconnect on Outlook's page in Apps did nothing: no question, no message,
and nothing reached the server. Each view's main is a copy of the last one
(`go` in app.js, `cloneNode(false)`), which copies its attributes but not
its listeners. `bindConnectorActs` marked a root it had wired with
`data-conn-acts`, so after the Apps list had been shown, the app's page
arrived already marked and its buttons were never wired. Connect on that
page was dead the same way.

Which roots listen is now kept in a `WeakSet` of the elements themselves,
which a copy does not inherit.

The panel had the opposite fault. It answered Connect and Disconnect in its
own handler, and the Apps panel also wired the Apps page's handler onto it,
so once that panel had been opened a click was answered twice: two
Disconnect questions, the second finding nothing to end, and two sign-in
pages for one Connect. The panel now wires the one handler when it is built
and has no Connect or Disconnect of its own.
