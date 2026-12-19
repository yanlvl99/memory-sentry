// Deferred actions (spicetify apply) cannot hear Cancel, and their effects have
// no rollback. Hide the button for the execute phase instead of offering a
// cancel that only takes effect after the long step already finished.
function HideCancel() {
    var record = Session.Installer.CreateRecord(2);
    record.IntegerData(1) = 2;
    record.IntegerData(2) = 0;
    Session.Message(0x0B000000, record);
    return 1;
}
