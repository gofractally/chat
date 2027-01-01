//! THE ROOM A DEVICE KEEPS: everything one device holds of ONE public room,
//! and the only way anything gets into it or out of it ([`HeldRoom`]).
//!
//! Pure, like the judge (`crate::room`), which it uses as it is: it reads
//! no chain, no clock and no store and draws no random bytes. The time,
//! the writer's key and standing and the room's settings are handed in
//! with each call ([`Writer`]), and every call that changes the value
//! answers WHAT TO WRITE ([`Writes`]): the caller keeps the rows, and the
//! value is made again from them ([`HeldRoom::from_rows`]).
//!
//! WHICH ROOM. A room's name is all that its lines and notes carry of
//! it, and a name is free again when its room is closed on chain. So the
//! value is of A NAME AND THE TIME THE ROOM WAS MADE, as the chain says
//! it; the head keeps both. A room of the name made at another time is
//! another room: what the caller read of a writer says which making it
//! was read for ([`Writer::made_ms`]), and a reading for another making
//! judges nothing here ([`Why::ReadForAnother`]); the caller that finds
//! the chain's room to be another makes the value of that one in this
//! one's place, and every row of this one is dropped
//! ([`HeldRoom::another`]).
//!
//! TAKING IN ([`HeldRoom::take_line`], [`HeldRoom::take_note`]). The value
//! computes the id, knows whether it was seen, and asks the judge. What
//! the judge dropped is dropped. What it accepted is kept, unless the
//! holder has a reason of its own ([`Why`]). PASSED ON is only what
//! arrived live, was accepted, and was kept or changed something: nothing
//! dropped, nothing that arrived as history, and no note that says
//! nothing new. A writer's rate is charged for what is passed on and for
//! nothing else. THESE TWO TAKE WHAT COMES AS IT IS WRITTEN. What was
//! written before comes in an answer to an ask this value made
//! ([`HeldRoom::take_answer`]) and by no other door: a line dated in the
//! past that comes by itself is out of its time, by the judge.
//!
//! WHAT IS KEPT. SLOTS, in one order, by ([`RoomKey`]) the line's time
//! (its milliseconds, then its counter) and then its id; at most `keep` of them (handed in at making, and held to at least 2 and at most `ROOM_KEEP`).
//! A slot is a LINE; or GONE, a line that was taken back: its text is not
//! in the value from that call on, the slot keeps its place and holds the
//! delete note; or ENDED, a line whose end has come: its place and its id
//! and nothing else. Over `keep`, the oldest slot leaves, whatever it is.
//! THE EDGE is the newest place the bound ever dropped. Nothing at or
//! under it is taken again, and it never moves back: so a line that was
//! held and taken back NEVER RETURNS, since its Gone slot leaves only as
//! the oldest, and then the edge is at or above it.
//!
//! MARKS are what is known of deletes of lines the value never held: the
//! delete note, by the note's time and then the line's id. A mark shows
//! a page nothing and takes no slot: a member that sends deletes of ids
//! nobody holds, for as long as it likes, pushes out no line. While its
//! mark is kept, the line is not taken if it comes. One at or under the
//! edge is dropped.
//! THERE ARE TWO SETS OF MARKS, each of at most `keep`. BY A RIGHT: the
//! notes of accounts that held the right to delete. Of a full set the
//! oldest leaves. A MEMBER'S OWN: the notes that show their author to be
//! the line's (`RoomDelete::signed`), which any member makes at will,
//! of lines that never were too. Of a full set the oldest OF THE SAME
//! WRITER leaves; where that writer has none there, the oldest of all.
//! So NO MEMBER'S NOTE PUTS OUT A MARK MADE BY A RIGHT, and a member
//! that has marks puts out its own. EACH SET KEEPS ITS OWN NOTE OF A
//! LINE, the newest of its kind: a line that its author and an
//! administrator both took back has a mark in each, and stays out while
//! either is dated at or after it. A member's own delete that comes in
//! an answer and makes a mark is held to its writer's rate by its own
//! date, as that writer's lines are and counted with them (below).
//! THAT IS A LIMIT: a line the value never held can return when its mark
//! has left its set, for `keep` newer notes by a right or for later
//! notes of its own author.
//!
//! A DELETE TAKES BACK A LINE DATED AT OR BEFORE THE NOTE, and one dated
//! before its line does nothing, in whichever order the two come: a note
//! that comes first gives the value no time for the line but its own. Of
//! two delete notes of one line the newer holds (the later time, and of
//! two of one time the larger id of the note), as of two pin notes.
//!
//! THE PIN. The holding pin note is kept, to be given on. The pinned line
//! is never the slot that leaves for the bound; it ends and is taken back
//! like any other. When the pin moves away from a slot at or under the
//! edge, that slot stood there for the pin alone and leaves at once. A
//! LIMIT: a line at or under the edge is not taken for being pinned (it
//! may be one that was taken back, and nothing is known of what the bound
//! dropped): of a pin that names one, a page reads the id and no line.
//!
//! THE END. Every call that changes the value is handed the time and
//! first turns the lines whose end has come ([`crate::room::line_end`],
//! as said when the line was taken) into Ended slots; nothing runs by
//! itself. What a page reads is asked with a time too and never shows an
//! ended line. An ended id that a held line names is known, not missing.
//! A LIMIT: a device that never held the ended line has no such slot; the
//! line is dropped by the judge if it comes, and its id stays missing
//! there.
//!
//! THE FLOOR is the lowest place the value was filled down to IN ORDER:
//! by a line handed in by itself, or by the lines that an answer gave in
//! their turn for what lies below the floor. What lies below it is asked
//! for from there down, so nothing between is passed by. A line that came
//! to stand below the floor otherwise (asked for by its id, or the pinned
//! line of a first answer, which goes before its turn) stands APART:
//! nothing is asked for its sake, a page is told that something is
//! missing above it, and the floor comes down past it in its time. The
//! floor is written (in the head), and never moves up.
//!
//! ASKED DOWN TO. The peer that answers judged a line when it took it;
//! the asker judges it now. A line whose author has since left the
//! room, was banned or was removed is given by every device that was
//! there and refused by every one that comes later. Such lines can fill
//! a whole answer, and then nothing of it is held and the floor stays.
//! So an answer to an ask for what lies below, whose lowest line in its
//! turn is not held, says the next ask FOR THE PEER THAT GAVE IT
//! ([`AnswerTook::more`]): what lies below that line. That peer is
//! followed down by itself from there, answer after answer, for as long
//! as it gives lines in their turn; the place it was asked down to is
//! its own, and no other peer is asked from it. THE FLOOR DOES NOT MOVE
//! FOR IT: what such an ask brings stands apart, and a page is still
//! told that something is missing above it, which is true. So a peer
//! that gives lines nobody holds at a low place hides nothing that
//! another peer has: the others are asked from the floor. With the edge
//! set, or of a peer that is spent, nothing is asked so.
//! NO PEER IS ASKED TWICE FOR A LINE IT GAVE SO. A peer that is
//! followed down is not sent the request for what lies below the floor:
//! its own asks are for all it holds there. It is counted for that
//! request when its own asking ends, as one that gave nothing more (or,
//! at a line that could not be checked, as said below). And from then
//! until it comes again it is sent no such request at all: the floor
//! only comes down, and it gave all it holds below the floor its asking
//! began under. (What the lines name is asked of every peer: a request
//! that is not sent to all asks for nothing by id, and the ids are
//! asked by themselves, by the ask that is due after it.) EACH PEER BY
//! ITSELF: what one peer gave so is not spared another, which is asked
//! for all it holds below the floor like every peer, so no peer hides a
//! line by being asked first (to spare the second what the first gave,
//! the value would have to believe the first that nothing lies between
//! the lines it gave). A peer that comes again is followed down again;
//! and nothing of this is written, so a value made again asks as one
//! that asked nobody. NOR WITHOUT
//! END: a line that the judge drops is counted against nobody, and a
//! peer that gave one such line a little lower in every answer would be
//! followed for ever. Each ask down is one of the asks that are counted
//! for that peer over a window of the device's clock (NO PEER IS ASKED
//! WITHOUT END, below): a peer leads the asking down as far as those
//! go, which is further than following an honest peer through all it
//! holds takes, and then it is shut. AND NOT UNDER A
//! LINE THAT COULD NOT BE CHECKED ([`Why::Unchecked`]): it is dated
//! before the chain's log of the room reaches, by the caller's own
//! reading of the chain, and so is everything under it. A peer whose
//! lowest line is such is counted, for the request, as one that gave
//! what could not be checked, and a page is told so
//! (`crate::room::Earlier::Unchecked`). It is not remembered beyond the
//! asking: each peer that comes is asked once for what lies below, and
//! may have what can be checked where another gave only what cannot.
//! WHAT A PAGE IS TOLD MEANWHILE ([`HeldRoom::earlier`]): while a peer
//! is followed down the request waits for it, and when its asking ended
//! with nothing more, nothing lies before the oldest line the page
//! shows, which is one of those that stand apart.
//!
//! WIPED ([`HeldRoom::wipe`]). When the chain says that an account is
//! banned from the room, has left it or was removed, the caller says so
//! once and every line the value holds of that account leaves: it is
//! shown to nobody and given to nobody, and its slot is free. The
//! marks of that account's own deletes stay, as marks of nothing. The
//! edge does not move: the judge keeps the lines out from then on, and
//! takes them again if the account is a member again.
//!
//! ASKING ([`HeldRoom::ask`]). WANTED: the ids that lines name and the
//! value does not know, what the newest lines name first; and before
//! them the pinned message's, while the value does not know it. With a
//! RANGE: the NEWEST GAP, from the slot below the lowest of the lines in
//! a row that name unknown messages, up to that line. With no gap left
//! to ask: everything below the floor (of a value that took nothing in
//! order: everything, a FIRST ASK); that is the request
//! `crate::room::earlier` reads, and only an answer to that ask is
//! counted for it, once for each peer asked. With the edge set nothing
//! below the floor is asked, and what the lowest lines name is what the
//! bound dropped.
//!
//! THE ASKS THAT ARE OPEN. The value remembers each ask it made and the
//! peers it went to, and takes an answer only for one of them, of a peer
//! it went to, ONCE ([`HeldRoom::take_answer`]). There are at most: one
//! for what lies below the floor; one for a gap, or by ids alone; and
//! of each peer four of its own: for what lies below the place it was
//! asked down to, of the round of asking for notes, for the lines
//! written since, and for what the peers before it were asked in vain.
//! [`HeldRoom::ask`] says an ask ONCE: none again
//! while it is open, and no other for a gap while one is waited for (a
//! peer it went to has neither answered nor left, and its gap is what
//! it was).
//!
//! ASKED IN VAIN IS NOT ASKED AGAIN. When every peer an ask went to has
//! answered or left ([`HeldRoom::peer_left`]): a gap that is as it was
//! is PASSED OVER, and the next gap down is asked; an id that did not
//! come is asked for no more. Both hold whatever comes above: a new
//! line that names what nobody has is one more id, and at most one more
//! gap, each asked once; nothing that was passed is asked again for it.
//! What lies below the floor is asked again only when the floor has
//! come down. It takes
//! EVERY peer that was asked, not the first to answer: one peer's empty
//! answer hides nothing that another has. A LIMIT: a peer that stays
//! and neither answers nor leaves holds the next ask for a gap, until
//! the caller says that it will answer nothing
//! ([`HeldRoom::peer_left`]).
//!
//! A PEER'S COMING TOUCHES THAT PEER ALONE ([`HeldRoom::peer_came`]).
//! The peer that comes is asked, and nobody else is: for the notes made
//! since and the lines written since; with the others, by the ask for a
//! gap that is waited for and by the request that stands, each as it
//! was made (they wait for its answer too from then on); and for what
//! the peers before it were asked in vain, in one ask of its own: the
//! ids that no peer brought, the newest lines' first, and the newest gap
//! that every peer left as it was. What is asked in vain of every peer
//! stays so for all of them: a peer that comes ten times is asked ten
//! times, and the peers that stay are asked nothing for it. What the
//! value holds about a peer (the lines taken of it, where it was asked
//! down to, its own asks that are open) is forgotten when THAT peer
//! comes, and not when another does. Not the two counts of a window,
//! below: no coming gives those back. LIMITS: of the gaps that every
//! peer passed over, a peer that comes is asked the newest, and of the
//! ids `MAX_ROOM_WANTED`; what it holds beyond those comes when a line
//! that came names it. And a value that is made again while its peers
//! stay has asked nothing: each is asked when the caller says that it
//! came.
//!
//! ANSWERING ([`HeldRoom::answer_to`]). Only what a page of the answerer
//! reads: a line that is held and has not ended. To a first ask the pin
//! note and the pinned line, before anything else. Then the wanted: the
//! line; of one that was taken back, the delete note. WHERE THE ASK HAS
//! A RANGE OF LINES TOO, THE WANTED LEAVE ROOM FOR IT: they go in only
//! while a line of the largest size, and one line more by the count,
//! still go in after them. (An ask names up to `MAX_ROOM_WANTED` ids,
//! and seven long lines fill an answer: where the lines at an asker's
//! floor name long lines far below, the wanted would else fill every
//! answer, the range would bring nothing, and the asker's floor would
//! stay where it is for good.) Then the range's
//! lines, from its newest end; and the notes DATED inside the range: the
//! pin note, the delete notes of lines this device held, those of lines
//! it never held, each kind the newest first. No line after one that did
//! not go in (for `most`, the counts or the frame), and no note after
//! one that did not. WHOLE: nothing was left out. START: whole, of a
//! range with no `after`, by a device whose own state is Start, which
//! is a device that made the room. NO ASKER GOES BY IT: it is one
//! peer's word, and an answer that brought nothing down is counted as
//! one that gave nothing, whatever it says of the room's start.
//!
//! NO PEER IS ANSWERED WITHOUT END. An answer costs its giver a walk of
//! what it holds and a packing for each record it puts in, and an ask
//! costs its asker nothing. So the value counts the answers it gives
//! each peer, by the peer's number, OVER A WINDOW OF ITS OWN CLOCK (the
//! time each call is handed; an hour, `ROOM_ANSWER_WINDOW_MS`), and in
//! one window gives a peer no more than give it TWICE everything the
//! value keeps (`crate::wire::room_window_answers`; what gives it once
//! is counted in `crate::wire::room_answers`), AND NEVER FEWER THAN
//! EIGHT COMINGS TAKE, however little it keeps: the floor, below. The
//! window begins with
//! the first answer counted in it, and an ask at or after its end
//! begins a new one. After those answers the peer is refused in one
//! word ([`Refused::Enough`]) until the window has passed, whatever it
//! asks for; and a peer that has no number under `ROOM_ASK_PEERS` is
//! refused so at once. A PEER'S COMING GIVES NOTHING BACK: a peer that
//! links again has the count it had. The count is in memory alone: a
//! value made again has answered nobody.
//! WHAT IT BOUNDS, at the worst: 64 peer numbers, each given
//! `room_window_answers(keep)` answers of at most `MAX_ROOM_ANSWER`
//! (16,320) bytes in an hour, which for a device that keeps `ROOM_KEEP`
//! is 996 answers a peer: some 1.04 GB an hour.
//! THE FLOOR. A coming takes its asks whatever the value keeps (three
//! of an honest peer that takes whole pages, and up to five), and
//! gives nothing back; twice what a value of 8 slots keeps is 12
//! answers, and of 2 slots 10. So that an honest peer whose link drops
//! three times in an hour is not refused by a device that keeps
//! little, a peer is
//! given in one window NO FEWER THAN EIGHT COMINGS TAKE AT MOST
//! (`crate::wire::ROOM_WINDOW_COMINGS` times
//! `crate::wire::ROOM_COMING_ASKS`: 40 answers), whatever is kept. It
//! is what a value of 64 slots or fewer gives. AT THE FLOOR THE WORST
//! IS 64 numbers times 40 answers of 16,320 bytes: some 42 MB an hour,
//! where by what is kept alone it was 12.5 MB for 8 slots. WHO GETS A
//! PEER NUMBER IS THE CALLER'S
//! MATTER: the bound is one of numbers, and it holds a peer only if
//! the caller gives one peer one number. (For the caller that links
//! devices: a number is given to an ACCOUNT's device for as long as the
//! page lives, not to a link; a device that links again keeps its
//! number, and so its count.)
//!
//! NO PEER IS ASKED WITHOUT END. The same count, seen from the other
//! end: the value counts EVERY ASK IT MAKES OF A PEER, by the peer's
//! number, over a window of its own clock, and makes of one peer no
//! more in one window than a peer answers at most
//! (`room_window_answers` of `ROOM_KEEP`). Every ask is counted: the
//! ones that go to every peer, each for every peer it is sent to; a
//! peer's own at its coming; and each next ask that an answer of its
//! leads to. A PEER WITH THAT MANY IS SHUT: it is none of the peers an
//! ask goes to, no answer of its leads to a next ask, and at its coming
//! it is asked nothing. (So is a peer with fewer asks left in its
//! window than a coming takes.) No peer's coming gives the count back,
//! its own neither.
//! THE WORD ([`HeldRoom::refused`]). A peer that says it answers no
//! more for now (`crate::wire::RoomRefused`) will answer nothing: no
//! ask waits for it, as of one that left. And it is shut for one window
//! of THIS device's clock from the word on. The other peers are asked
//! as before.
//! AFTER THE WINDOW ([`HeldRoom::again`]) a peer that was shut is asked
//! AS ONE THAT CAME: for the notes and the lines since, by the asks
//! that stand, and for what was asked in vain. Nothing goes by a timer:
//! the caller looks where it asks what is due, which is an event (an
//! answer taken, a peer that came or left), and the peer's own coming
//! after the window does the same. (For the caller that links devices:
//! a peer is asked so WHETHER OR NOT IT IS LINKED NOW. The value knows
//! how many numbers were given out, and not who is there. An ask so
//! said for a peer that is gone is answered with
//! [`HeldRoom::peer_left`], as any ask of a peer that will not answer:
//! else the asks that peer was taken into wait for it.)
//! WHAT A PAGE IS TOLD MEANWHILE
//! ([`HeldRoom::earlier`]): while EVERY peer there is to ask is shut,
//! "not now", with the earliest time of this device's clock at which
//! one of them is asked again (`crate::room::Earlier::NotNow`); neither
//! that there is more to ask for, nor that nothing earlier was given.
//! LIMITS: a peer that was shut while
//! it was followed down is followed down anew after its window, from
//! the floor's request, as a peer that comes is. And two honest devices
//! count by two clocks: a device that spent a whole window's asks on a
//! peer and asks it again the moment its own window ends may find the
//! peer's window a moment from its end, and is then shut for a window
//! more by the word. AND A MEMBER CAN SPEND OTHER DEVICES' ASKS: what a
//! line names and nobody holds is asked of every peer, once. A member
//! that writes lines naming messages that do not exist, as fast as its
//! rate allows, has each device that hears them make up to one ask a
//! line of each of its peers. ONE such writer at the default interval,
//! a line a second, spends a window's asks in about seventeen minutes
//! (996 asks, one a line); k such writers spend them in a k-th of that,
//! down to what an ask's way there and back allows. Until that window
//! ends the devices that heard them get no history from one another.
//! What stops it is the ban, at which a writer's lines leave
//! ([`HeldRoom::wipe`]).
//!
//! TAKING AN ANSWER ([`HeldRoom::take_answer`]). The caller hands the ask
//! back with it, and says which peer gave it. ONLY AN ANSWER TO AN ASK
//! THAT IS OPEN FOR THAT PEER IS TAKEN, ONCE: of an answer to an ask a
//! peer wrote itself, of a second answer to one ask, and of an answer by
//! a peer the ask did not go to, nothing is ([`Why::NotAsked`]). Of one
//! that is taken, as history, the notes before the lines: a line
//! whose id was wanted or whose place is inside the range; a note that
//! names a wanted id or is dated inside the range (a first ask's range
//! is everything). Nothing else ([`Why::NotAsked`]); and nothing of a
//! writer the caller knows nothing of ([`Why::UnknownWriter`]): it reads
//! of the writer and hands the answer in again (the ask stays open for
//! that peer until then), and only then is the answer counted and does
//! the floor come down. (A writer THE CHAIN DOES NOT HAVE is another
//! matter: its record is refused and the answer is counted,
//! [`Why::NoKey`].) ONE ANSWER AN ASK, ALSO WHILE IT WAITS: the answer
//! that waits so is the one answer of its peer to that ask. The value
//! remembers which it was (a hash of its bytes, and of the ask's), and
//! until it is counted takes that answer alone, handed in again: OF
//! ANY OTHER ANSWER OF THAT PEER TO THAT ASK NOTHING IS JUDGED
//! ([`Why::NotAsked`]), and the caller is asked of no writer for it.
//! So a peer has the records of one answer judged for each ask that is
//! made of it, and the asks made of it are counted (above): the caller
//! keeps no count of its own. (What does not pack as an answer of the
//! wire is no answer, and nothing of it is taken either.) What waits
//! is forgotten when its peer leaves or comes. (For the caller that
//! links devices, WHAT THE CHECKS WALK OF THIS AND WHAT THEY DO NOT.
//! That a second answer is taken of nothing: for the request, an ask
//! for a gap or by ids, a peer's own ask for the lines since and for
//! what was asked in vain, and the asks of a round of notes; NOT for a
//! peer's own ask for what lies lower once it brought nothing to ask
//! on from. That no other answer is judged WHILE ONE WAITS for a
//! writer: for the request and an ask for a gap or by ids; NOT for a
//! peer's own asks, which the same lines decide. A link that can hand
//! one answer in twice is to be tried with those before it is relied
//! on.) IN THEIR TURN are the
//! lines inside
//! a range that does not begin under the floor (an answer gives a range
//! from its newest end) that were not asked for by their ids, and of a
//! first answer not the line its pin note names: the floor comes down to
//! the lowest of them that is held. A line OUTSIDE what was asked brings
//! no floor down, though the value holds it: any peer could else answer
//! a gap's ask with a line that stands apart, and what lies between it
//! and the floor, which nobody asked for, would be read as filled.
//! A LIMIT: lines in a gap that an answer filled from its newest end are
//! asked on only while the lowest that came names another.
//!
//! THE CEILING, AND THE NOTES MADE SINCE ([`HeldRoom::peer_came`]). A
//! note is dated when it is MADE, not where its line stands: a delete
//! made today of last week's line is dated today, where no gap is and
//! nothing below the floor reaches. A device that was there took it as
//! it was written. One that was away asks for it, of whoever kept it:
//! a note is its author's by its signature and its right is the chain's
//! word, so it is believed from any peer, and its author need not be
//! there.
//! THE CEILING is a time, written in the head: the notes dated up to it
//! were asked for and given. THE ROUND of asking is one for as long as
//! the value lives, and EACH PEER ENTERS IT WHEN IT COMES
//! ([`HeldRoom::peer_came`]), by an ask for the NOTES ALONE
//! (`RoomAsk::most` 0) from the time of THE CEILING THE DEVICE CAME
//! BACK WITH, which is the one in its rows when the value was made or
//! made again; with none, from the beginning. EVERY PEER IS ASKED FROM
//! THERE until the value is made again: no peer that comes is asked
//! from a ceiling that another peer raised since. A peer that comes
//! again enters anew, and what it gave before counts no more; the
//! others' part of the round goes on as it was. It is asked when a peer
//! comes, never by a clock: the value is handed no time for it.
//! ANSWERED ([`HeldRoom::answer_to`]) with the notes inside the stretch
//! (`RoomRange::noted`), the pin note, the delete notes of lines held
//! and those of lines never held alike: THE NEWEST FIRST, WHATEVER THEY
//! ARE, and no line. (To an ask that asks for lines too the notes go by
//! their kind, as said above. That order cannot be given on: an answer
//! cut among the deletes of held lines would be followed from there
//! down, and every mark dated above the cut would be passed by. So what
//! is given on is in ONE order, by the notes' places, and the cut is a
//! place.)
//! TAKEN ([`HeldRoom::take_answer`]) as history, each note judged like
//! any other. No line of such an answer is taken for its stretch, and
//! none is in its turn. EACH PEER IS FOLLOWED BY ITSELF: an answer of
//! `MAX_ANSWER_NOTES` notes may have more under it, and what became of
//! it says the next ask FOR THAT PEER ([`AnswerTook::more`]): the same
//! stretch, up to the place of the lowest note it gave. An answer of
//! fewer: that peer is DONE. A peer is asked at most `ROOM_NOTE_PAGES`
//! times in a round: as often as gives every note that a device keeping
//! `ROOM_KEEP` can hold, which are the delete notes of its slots, the
//! marks of both sets and the pin note (`crate::wire::room_notes`). One
//! that still gives a full answer then is left. A peer that was not
//! asked is not followed and not counted.
//! WHAT A PEER BROUGHT, once it is done: the time of the newest note it
//! gave in the round which the judge believed (now, or when the device
//! first took it). A note that no judge saw is not believed: one outside
//! what was asked, and one dated where the chain's log of the room does
//! not reach ([`Why::Unchecked`]). IT IS CAPPED BY THE DEVICE'S OWN
//! TIME: a note dated later than the time its answer is taken at counts
//! as dated then, so a writer whose clock runs ahead brings nothing
//! above that time. (A note dated later than that time and the window
//! is refused by the judge, as history too: `crate::room`.)
//! THE CEILING IS WRITTEN ONLY WHEN NO ASK OF THE ROUND IS OPEN: every
//! peer in it is done, was asked as often as a round asks one peer, or
//! left ([`HeldRoom::peer_left`]); and again each time that is so after
//! a peer entered. It is then THE LOWEST of what the peers
//! brought that were done since the value was made or made
//! again, less the judge's own window (`ROOM_LIVE_WINDOW_MS`: a note
//! dated that much before another may still be on its way as it is
//! written); and never under the ceiling the device came back with. So
//! ONE PEER DOES NOT SPEAK FOR ALL: a peer that gives one note dated
//! now, made up or true, and leaves the others out puts no ceiling
//! above what another peer brought, and every peer that comes later is
//! asked from where the device came back all the same. A peer that
//! brought nothing (it says that nothing is new, or nothing it gave
//! was believed) raises nothing and holds nothing down: two devices
//! that come back together and ask each other first leave each other's
//! ceiling where it was.
//! THE PRICE: until the value is made again, each peer that comes
//! gives the notes made since the device came back once more.
//! LIMITS. A device that is made again after rounds in which every peer
//! that answered left a note out comes back with their ceiling: what
//! every peer it asked kept from it, it does not learn. A device learns
//! only of the notes that a peer it asks kept: the pin note that holds,
//! and the deletes that its slots and its marks hold. Of a peer that
//! keeps more than a device of `ROOM_KEEP` can, the oldest are not
//! asked for.
//!
//! THE LINES WRITTEN SINCE ([`HeldRoom::peer_came`]). A line names the
//! lines before it, so a device learns that lines are missing as soon as
//! ONE newer line comes. If nobody writes after, none comes: no gap is
//! known, and nothing below the floor reaches above the newest slot. So
//! EACH PEER THAT COMES ([`HeldRoom::peer_came`]) is asked for WHAT
//! STANDS ABOVE THE VALUE'S NEWEST
//! SLOT: an ask like any other, with a stretch and no ids, answered and
//! taken as any other is. The answer gives the stretch from its newest
//! end. Where more was written than an answer holds, the lowest line
//! that came names one the device does not hold: that is a gap, and
//! [`HeldRoom::ask`] asks it down as it does every gap. A value with no
//! slot asks nothing here: its first ask is for everything. It is asked
//! when a peer comes, never by a clock.
//! LIMITS. A peer can leave lines out, as in any answer; the next peer
//! that comes is asked again. A line dated under the newest slot (one
//! writer's clock may be ahead of another's by the judge's window) is
//! not in the stretch: it comes when a line that came names it. And a
//! gap is known only by what lines name: under a line that names
//! nothing, nothing is asked.
//!
//! WRITING ([`HeldRoom::to_write`]). What a line written on this device
//! at a time carries: THE TIME is the device's own clock, and where a
//! held line stands at that millisecond or the device wrote there before,
//! the next counter after it; so a line stands after every line its
//! writer held that is not dated later than the writer's clock, its own
//! earlier lines among them. A line dated later than the device's clock
//! moves nothing: one writer's fast clock does not pull another's
//! forward. IT NAMES the newest lines that a page reads and no held line
//! names, at most `MAX_ROOM_PARENTS`, and of them only lines not dated
//! later than the device's clock. That is the writer's rule: no line is
//! refused for what it names (`crate::room`).
//!
//! A NOTE WRITTEN HERE ([`HeldRoom::to_delete`], [`HeldRoom::to_pin`]).
//! Its time is the device's clock too, with two rules that a line does
//! not have. A DELETE IS DATED NO EARLIER THAN THE LINE IT NAMES: a line
//! may be dated ahead of an honest clock, by the judge's window, and a
//! delete dated before its line takes back nothing, on any device, and
//! its writer is told nothing. So where the value holds the line and
//! the line is dated after the clock, the note carries the line's own
//! time. A PIN STANDS AFTER THE PIN NOTE THAT HOLDS, for the same
//! cause: of two the newer holds. And a delete of a held line of the
//! writer's own shows its author to be the line's
//! (`RoomDelete::signed`), which needs no right. A LIMIT: of a line the
//! value does not hold it knows neither the time nor the author, and
//! the note is dated by the clock and shows nothing.
//!
//! EVERY BOUND, and what holds it:
//! - slots (lines, Gone, Ended together): `keep`, by the oldest leaving;
//! - marks: `keep` made by a right and `keep` made by a member's own
//!   delete, by the oldest leaving (of a member's own: that writer's
//!   oldest first);
//! - the edge and the floor: one place each; the ceiling, the one the
//!   device came back with, and the lowest that a peer brought: one
//!   time each;
//!   the place each peer was asked down to: one a peer, of at most
//!   `ROOM_ASK_PEERS`;
//! - the round of asking for notes: of each of at most `ROOM_ASK_PEERS`
//!   peers, a place and two numbers;
//! - the answers given to each peer, and the asks made of each, in the
//!   window that is open for it: a time and a number of each a peer, of
//!   at most `ROOM_ASK_PEERS`;
//! - the delete note of a Gone slot or a mark: one each; the pin note: one;
//! - which lines are whose, for the rate by their dates: one place a
//!   Line slot; which marks are whose, and of which set: two places a
//!   mark; the lines taken from each peer: one number a peer, of at
//!   most `ROOM_ASK_PEERS`;
//! - the writers' rates: `ROOM_RATES`. A writer with nothing on account
//!   is let go, and NO WRITER THAT HAS ANYTHING ON ACCOUNT IS PUT OUT for
//!   another: a live line or note of one more writer is not taken
//!   ([`Why::Busy`]). So a writer has a burst again only when the rule
//!   itself gives it one. SAID EXACTLY: a writer keeps its place from
//!   its line until its count clears, which is one interval for one
//!   line and ten for a burst. So within any ONE interval a device
//!   hears at most `ROOM_RATES` writers live; and `ROOM_RATES` accounts
//!   that each write one line an interval hold every place for as long
//!   as they go on: every other writer is [`Why::Busy`] on every
//!   device, and heard by nobody live. At an interval of an hour that
//!   takes them 4,096 lines an hour. The counts of the notes written by a
//!   right are kept apart, as many again; they clear within ten seconds,
//!   so what members write never keeps an administrator's note out;
//! - what is remembered of asking: the asks that are open, two with
//!   a bit a peer and four of each peer's own, of at most
//!   `ROOM_ASK_PEERS` peers; of an answer that waits for a writer the
//!   caller has not read, two hashes for each ask that is open for its
//!   peer; the gaps passed over, at most one a slot
//!   and one; the
//!   ids asked for in vain, which are ids that held lines name or the
//!   pinned one, at most `keep` times `MAX_ROOM_PARENTS` and one, and
//!   those of the asks that are open, `MAX_ROOM_WANTED` each; the ids
//!   that held lines name and the lines no held line names: as many
//!   again;
//! - seen: nothing of its own. A line is seen while its slot is a Line or
//!   Ended; a note while it is the holding pin note or the note of a Gone
//!   slot or a mark. What could come again otherwise is stopped by a rule:
//!   the edge, [`Why::TakenBack`], [`Why::Older`].
//!
//! Each thing a writer has believed live costs its rate once and takes at
//! most one slot or one mark, so a member writing as fast as its rate
//! allows moves the bounds by nothing.
//!
//! HISTORY IS HELD TO ITS WRITER'S RATE BY THE LINES' OWN DATES. What
//! comes live costs its writer its rate as it arrives (`crate::room`).
//! What comes in an answer arrives when its giver likes, so it is held
//! by what the value holds and by no clock: of one writer no more than
//! `ROOM_RATE_BURST` lines, and then one for each interval, may stand in
//! any stretch of time; a line that would make it more is left
//! ([`Why::PastRate`]). The marks of that writer's own deletes count
//! with its lines, and a mark that would make it more is left the same
//! way: live, a line and an own delete cost the one rate. The interval
//! is the one in force now. So nobody
//! puts more of its lines into a stretch of a room, through whatever
//! peer, than it could have written there live. Said plainly: after the
//! interval is made longer, a device that comes later is given of each
//! writer's earlier lines only as many as the new interval allows.
//! LIMITS: a line that was taken back or has ended is counted no more.
//! And a writer whose own device was made again has its burst forgiven
//! there (below): lines of a second burst stand on the devices that
//! heard them live, and are left by those that come later.
//! AND NO MORE LINES ARE TAKEN FROM ONE PEER, between two of its comings
//! ([`HeldRoom::peer_came`]), than the value keeps: a line it gives
//! after that, which would else be taken, is left ([`Why::Enough`]),
//! and it need be asked no more ([`HeldRoom::spent`]). A peer has a number under `ROOM_ASK_PEERS`,
//! which is the caller's for it from its coming on.
//!
//! ROWS. Row 0 is the head; every slot and every mark is one row, at the
//! lowest free number from 1; the head says the highest in use (at most
//! three times `keep` and two), so one room is read alone by its
//! numbers. A call that takes a line or a note
//! puts at most 2 rows and drops at most 2, and beyond those: one put for
//! each line that ended by the time handed in, and one drop for each mark
//! that a risen edge passed. An answer taken writes what its notes and
//! its lines write one by one, as one answer. NOT WRITTEN: the writers'
//! rates, what is remembered of asking (the asks that are open are
//! part of it, and which answers wait), the round of asking for
//! notes, how many lines each
//! peer gave, where each was asked down to, the answers given to each
//! peer and the asks made of each in its window, the ceiling the device
//! came back with (it is the written one when the value is made), and
//! the lowest that a peer brought. A value made again has every writer
//! with nothing on account (a burst is forgiven), and has asked
//! nothing: no ask is open, and no peer has entered its round.
//!
//! TWO VALUES THAT TOOK THE SAME accepted lines and notes show a page the
//! same, in whatever order they came, WHILE NEITHER HAS DROPPED FOR ITS
//! BOUND. At the bound the order tells: a line taken back after it was
//! held keeps a slot, one taken back before it came keeps none.

use crate::clear::{room_line_id, room_line_id_of, room_line_signed, room_note_id};
use crate::keys::{hash, PinnedKey};
use crate::room::{
    believe_note, earlier, judge_line, line_end, rate_interval, Accepted, Arrival, Asked, Before,
    Dropped, Earlier, Judged, Pinned, Rate, Reception, Room, Standing, WorkAsked,
};
use crate::wire::{
    pack, Account, RoomAnswer, RoomAsk, RoomDelete, RoomGone, RoomHead, RoomImage, RoomKept,
    RoomKey, RoomLine, RoomLineSigned, RoomName, RoomNote, RoomNoteWhat, RoomRange, RoomRefusal,
    RoomRefused, RoomRow, RoomRowWhat, room_window_answers,
    MAX_ANSWER_LINES, MAX_ANSWER_NOTES, MAX_LINE_IN_ANSWER, MAX_ROOM_ANSWER, MAX_ROOM_PARENTS,
    MAX_ROOM_WANTED, ROOM_ANSWER_WINDOW_MS, ROOM_ASK_PEERS, ROOM_COMING_ASKS, ROOM_KEEP,
    ROOM_LIVE_WINDOW_MS, ROOM_NOTE_PAGES, ROOM_RATES, ROOM_RATE_BURST, ROOM_RATE_EVERY_MS,
};
use crate::Id;
use std::cmp::Reverse;
use std::collections::{BTreeMap, BTreeSet};

/// What the caller read of a writer, for the line or the note handed in
/// with it: the key row, the standing, and the room's settings
/// (`crate::room::Room`; which of them is read for the record's own date
/// and which now: `crate::room`).
///
/// IT SAYS WHAT IT WAS READ FOR: the room, by its name and the time it
/// was made, and the record's own date. The
/// settings and the writer's rights are those of that date in that room,
/// so one reading serves the records of one date in one room. Handed in
/// with a record of another date, or to the value of another room (of
/// another name, or of this name and made at another time), it
/// judges nothing: the record is refused ([`Why::ReadForAnother`]). A
/// caller that read "for now", or for the room a record names and not
/// the one it came in for, is told so and is not believed.
///
/// THE KEY ROW IS THE ONE OF THE VERSION THE RECORD NAMES, as the chain
/// has it NOW: the keys in force, or an earlier version that the chain
/// keeps (the newest eight in all), and then `replaced_ms` says when the
/// next version was set. The caller reads it anew for what comes live,
/// never from what it kept: under keys that were replaced the judge
/// takes nothing live and nothing dated from the replacement on
/// (`crate::room`), so a key that was replaced because it leaked signs
/// nothing new that is taken. `set_ms` says when that version was set,
/// and nothing dated before that (less the window of the clocks) is
/// taken under it either. What its account signed before stands for
/// a device that comes later as it did for those that were there. A
/// VERSION THE CHAIN KEEPS NO LONGER is not handed in: the caller says
/// [`Reads::NoKey`], and the record is refused and done with. Said
/// plainly: after an account set new keys eight times, newcomers are
/// cut off from what it signed under the first.
///
/// ONE RECORD AT A TIME. A writer's rates are read, judged by and written
/// inside one call of [`HeldRoom::take_line`] or [`HeldRoom::take_note`],
/// and an answer is taken record by record through the same door: two
/// lines of one writer are never judged against one reading.
#[derive(Debug, Clone)]
pub struct Writer {
    /// The room it was read for, and the date of the record it was read
    /// for.
    pub room: RoomName,
    pub at_ms: u64,
    /// The time that room was made, as the chain says it now, in
    /// milliseconds: which room of the name it was read for.
    pub made_ms: u64,
    pub key: PinnedKey,
    /// When that version of the keys was replaced, in milliseconds;
    /// none: it is the one in force (`crate::room::Reception`).
    pub replaced_ms: Option<u64>,
    /// When that version of the keys was set, in milliseconds: a record
    /// dated earlier than that, by more than the window of the clocks,
    /// is not of it (`crate::room::Dropped::BeforeKey`).
    pub set_ms: u64,
    pub standing: Standing,
    pub admins_only: bool,
    pub wait_ms: u64,
    pub timer: u32,
    pub every_ms: u64,
    /// The work asked of a line: the effort in force at the line's date,
    /// and the block the line names as the chain has it
    /// (`crate::room::WorkAsked`). For a note: the default.
    pub work: WorkAsked,
}

/// What a line written on this device carries ([`HeldRoom::to_write`]):
/// its time, and the lines it names, in the order of their ids.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Writing {
    pub at_ms: u64,
    pub tick: u16,
    pub parents: Vec<Id>,
}

/// What a note written on this device carries: its time, and what it
/// says ([`HeldRoom::to_delete`], [`HeldRoom::to_pin`]).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Noting {
    pub at_ms: u64,
    pub tick: u16,
    pub what: RoomNoteWhat,
}

/// Why a peer's ask is given no answer: one word
/// ([`HeldRoom::answer_to`]).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Refused {
    /// The ask is for another room.
    OtherRoom,
    /// The peer was answered, in the window of this device's clock that
    /// is open for it, as often as gives it twice all that this device
    /// keeps, or as often as eight comings take where that is more
    /// (`crate::wire::room_window_answers`), or it has no number
    /// that is counted. It is answered again when the window has
    /// passed, and not for coming again. THE PEER IS TOLD
    /// (`crate::wire::RoomRefused`), and asks this device nothing more
    /// until a window of its own clock has passed
    /// ([`HeldRoom::refused`]).
    Enough,
}

impl Refused {
    /// THE WORD THE PEER IS TOLD in the place of an answer: that it is
    /// answered no more for now. None: of an ask for another room than
    /// the one it was linked for, the peer is told nothing.
    pub fn word(self, room: &RoomName) -> Option<RoomRefused> {
        match self {
            Refused::OtherRoom => None,
            Refused::Enough => Some(RoomRefused {
                room: room.clone(),
                why: RoomRefusal::Enough,
            }),
        }
    }
}

/// A COUNT OVER A WINDOW OF THE DEVICE'S OWN CLOCK: when the window began,
/// and what was counted in it. A window is `ROOM_ANSWER_WINDOW_MS` long
/// and begins with the first thing counted in it; a time at or after its
/// end begins a new one. In memory only.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
struct Counted {
    began_ms: u64,
    count: u32,
}

impl Counted {
    /// The count as it stands at `now_ms`: the one that was, while its
    /// window is open; else a new one, which begins now with nothing. A
    /// CLOCK THAT WENT BACK GIVES NOTHING BACK: the window then begins
    /// now, with all that was counted in it.
    fn at(was: Option<Counted>, now_ms: u64) -> Counted {
        match was {
            Some(was) if now_ms < was.began_ms => Counted {
                began_ms: now_ms,
                ..was
            },
            Some(was) if now_ms - was.began_ms < ROOM_ANSWER_WINDOW_MS => was,
            _ => Counted {
                began_ms: now_ms,
                count: 0,
            },
        }
    }
}

/// THE ASKS A DEVICE MAKES OF ONE PEER IN ONE WINDOW of its own clock, at
/// most: as many as the peer answers at most, where it keeps as much as a
/// device may (`crate::wire::room_window_answers` of `ROOM_KEEP`).
const PEER_ASKS: u32 = room_window_answers(ROOM_KEEP);

/// The asks a peer's coming takes, at most
/// (`crate::wire::ROOM_COMING_ASKS`, where the floor of a window's
/// answers is counted from it too).
const COMING_ASKS: u32 = ROOM_COMING_ASKS;

/// A reason of the holder's own not to take what the judge accepted.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Why {
    /// A line that the value knows was taken back.
    TakenBack,
    /// At or under the edge, or older than everything a full value holds.
    BeyondKept,
    /// Live, and `ROOM_RATES` other writers are on account.
    Busy,
    /// In an answer: with it, more lines of its writer (and marks of its
    /// own deletes) would stand in a stretch of time than the writer's
    /// rate allows there.
    PastRate,
    /// In an answer of a peer that gave, since it came, as many lines as
    /// the value keeps: it would else have been taken.
    Enough,
    /// A note that is not newer than the one of its kind that holds.
    Older,
    /// A delete dated before the line it names.
    BeforeItsLine,
    /// A delete that names a note the value holds.
    NotALine,
    /// A delete of a line whose end has come.
    LineEnded,
    /// In an answer, and not what the ask it answers asked for.
    NotAsked,
    /// In an answer, by a writer of whom the caller knows nothing yet.
    UnknownWriter,
    /// In an answer, and dated before the chain's log of the room's
    /// changes reaches: it could not be checked, and is refused as
    /// history ([`Reads::BeyondReach`]).
    Unchecked,
    /// In an answer, by a writer the chain does not have: there is no key
    /// row of the version the record names, or the chain keeps that
    /// version no longer ([`Reads::NoKey`]). Refused, and done with.
    NoKey,
    /// What the caller read of the writer was read for another room (of
    /// another name, or of this name and made at another time) or for
    /// another date than the record's ([`Writer`]): nothing was judged
    /// by it.
    ReadForAnother,
}

/// What the caller read of a writer FOR A RECORD'S OWN DATE, for a record
/// of an answer. One of these four words, and no other: a reader that
/// has nothing to hand in says which of the three it is.
#[derive(Debug, Clone)]
pub enum Reads {
    /// What the chain says of it for that date.
    Writer(Writer),
    /// Nothing yet: the caller reads the chain and hands the answer in
    /// again. Until then the answer is counted for nothing.
    NotYet,
    /// The chain's log of the room's changes does not reach that date:
    /// which settings were in force and which rights the writer held
    /// could not be checked. The record is refused as history, for good:
    /// never a guess, and never "unknown means held".
    BeyondReach,
    /// THE CHAIN HAS NO SUCH WRITER: no key row of the version the record
    /// names. The account has none, or the version is one the chain
    /// keeps no longer (it keeps the newest eight), or one it does not
    /// have. The caller read, and there is nothing to read again: the
    /// record is refused and the answer is counted ([`Why::NoKey`]).
    NoKey,
}

/// What became of a line or a note that was handed in.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Outcome {
    /// Accepted, and kept: a line has its slot; a note holds.
    Kept,
    /// The judge dropped it.
    Dropped(Dropped),
    /// The judge accepted it, and the holder did not take it.
    Left(Why),
}

/// What the caller's store is to do after a call: the rows to put, and
/// the numbers of the rows to drop. No number is in both, and none is
/// there twice.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Writes {
    pub put: Vec<RoomRow>,
    pub drop: Vec<u32>,
}

impl Writes {
    fn put(&mut self, row: RoomRow) {
        self.drop.retain(|n| *n != row.n);
        self.put.retain(|put| put.n != row.n);
        self.put.push(row);
    }

    fn dropped(&mut self, n: u32) {
        self.put.retain(|put| put.n != n);
        self.drop.push(n);
    }
}

/// The answer to a line or a note handed in.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Took {
    pub what: Outcome,
    /// Whether the device hands it to its neighbours.
    pub pass_on: bool,
    pub writes: Writes,
}

/// What became of an answer handed in: of each of its notes and of each
/// of its lines, in their order there.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct AnswerTook {
    pub notes: Vec<Outcome>,
    pub lines: Vec<Outcome>,
    pub writes: Writes,
    /// The next ask FOR THE PEER THAT GAVE THIS ANSWER, and for no other.
    /// It answered an ask for notes alone with as many as an answer
    /// holds, and may hold more under the last; or it answered an ask
    /// for what lies below with lines of which the lowest is not held,
    /// and is asked for what lies below that one. The caller sends it
    /// to that peer, and hands it back with the peer's answer.
    pub more: Option<RoomAsk>,
}

/// A round of asking for the notes made since. In memory only.
#[derive(Debug, Clone)]
struct Round {
    /// Where its asks begin: the ceiling's time when the round began.
    after: RoomKey,
    /// What each peer that was asked gave, by its number: at most
    /// `ROOM_ASK_PEERS` of them.
    gave: BTreeMap<u32, Gave>,
}

/// What one peer gave in a round.
#[derive(Debug, Clone, Copy)]
struct Gave {
    /// Where the ask that is open for it ends: an answer of its is taken
    /// for that ask alone, once. None: it is done, or was asked as often
    /// as a round asks one peer, or left.
    open: Option<RoomKey>,
    /// Its answers that were counted.
    pages: u32,
    /// The time of the newest believed note among them, and no later
    /// than the time its answer was taken at.
    newest: Option<u64>,
    /// It gave fewer notes than an answer holds: none lies under them.
    done: bool,
}

/// Whether the judge accepted a note: now, or when the device first took
/// it. What the holder left for a reason of its own, the judge had
/// accepted; but NOT what no judge saw: a note that was not asked for,
/// one of a writer the caller knows nothing of or the chain does not
/// have, one dated where the chain's log does not reach, and one handed
/// in with what was read for another room or date.
fn believed(what: &Outcome) -> bool {
    match what {
        Outcome::Left(Why::NotAsked | Why::UnknownWriter | Why::Unchecked) => false,
        Outcome::Left(Why::NoKey | Why::ReadForAnother) => false,
        Outcome::Kept | Outcome::Left(_) | Outcome::Dropped(Dropped::Seen) => true,
        Outcome::Dropped(_) => false,
    }
}

/// The bit of peer number `from` among the peers that are asked; none
/// for a number that is not asked.
fn bit(from: u32) -> u64 {
    match from < ROOM_ASK_PEERS {
        true => 1 << from,
        false => 0,
    }
}

/// The bits of the peers numbered under `peers`.
#[cfg(test)]
fn bits(peers: u32) -> u64 {
    match peers.min(ROOM_ASK_PEERS) {
        ROOM_ASK_PEERS => u64::MAX,
        peers => (1 << peers) - 1,
    }
}

/// AN ASK THAT IS OPEN: the value made it, and takes an answer to it of
/// each peer it went to, once.
#[derive(Debug, Clone)]
struct Open {
    ask: RoomAsk,
    /// The peers it went to: a bit each, of at most `ROOM_ASK_PEERS`.
    to: u64,
    /// Those of them that answered, or left: a bit each.
    answered: u64,
    /// Of the ask for what lies below the floor: those of them that were
    /// counted as having given nothing (`Asked::empty`).
    none: u64,
}

impl Open {
    fn of(ask: &RoomAsk, to: u64) -> Open {
        Open {
            ask: ask.clone(),
            to,
            answered: 0,
            none: 0,
        }
    }

    /// The peers whose answer is waited for.
    fn waited(&self) -> u64 {
        self.to & !self.answered
    }

    /// Whether an answer of peer `from` to `ask` is waited for.
    fn waits(&self, ask: &RoomAsk, from: u32) -> bool {
        self.ask == *ask && self.waited() & bit(from) != 0
    }

    /// Peer `from` answered, or left; whether that is new.
    fn answered(&mut self, from: u32) -> bool {
        let waited = self.waited() & bit(from) != 0;
        self.answered |= self.to & bit(from);
        waited
    }

    /// Whether every peer it went to answered, or left.
    fn over(&self) -> bool {
        self.waited() == 0
    }

    /// PEER `from` CAME, and this ask goes to it too: its answer is
    /// waited for, whatever it answered before it came.
    fn joined(&mut self, from: u32) {
        self.to |= bit(from);
        self.answered &= !bit(from);
        self.none &= !bit(from);
    }
}

/// THE REQUEST for what lies below the floor: its ask, and what came of
/// it so far, a bit a peer (`crate::room::Asked` counts them).
#[derive(Debug, Clone)]
struct Below {
    open: Open,
    /// When it was made, or when the last peer that came was taken into
    /// it.
    at_ms: u64,
    /// The peers whose answer brought the floor down.
    gave: u64,
    /// Those whose lowest line could not be checked.
    unchecked: u64,
    /// THE PEERS THAT ARE FOLLOWED DOWN BY THEMSELVES while it stands:
    /// they are not sent it (each is asked already for all it holds
    /// below the floor), and each is counted for it when its own asking
    /// ends.
    walks: u64,
}

impl Below {
    /// What `crate::room::earlier` reads of it.
    fn asked(&self) -> Asked {
        Asked {
            at_ms: self.at_ms,
            peers: self.open.to.count_ones(),
            gave: self.gave.count_ones(),
            empty: self.open.none.count_ones(),
            unchecked: self.unchecked.count_ones(),
        }
    }

    /// The peers it was sent to whose answer is waited for.
    fn sent(&self) -> u64 {
        self.open.waited() & !self.walks
    }

    /// Peer `from` is asked no further down: it is counted as one that
    /// gave only what could not be checked (`wall`), or nothing.
    fn ended(&mut self, from: u32, wall: bool) {
        self.walks &= !bit(from);
        if self.open.answered(from) {
            match wall {
                true => self.unchecked |= bit(from),
                false => self.open.none |= bit(from),
            }
        }
    }
}

/// A PEER THAT IS FOLLOWED DOWN BY ITSELF, or was since it came: its own
/// ask for what lies below the place it was asked down to.
#[derive(Debug, Clone)]
struct Down {
    ask: RoomAsk,
    /// Its answer is waited for. Not: the peer's answer to it brought
    /// nothing to ask on from, and it is asked no further down.
    open: bool,
    /// It ended at a line that could not be checked.
    wall: bool,
}

/// THE ANSWER THAT WAITS: what a peer answered an ask with, while the
/// caller reads of a writer in it. Which ask and which answer, each by
/// the SHA-256 of its packed bytes (a hash with no label: nothing
/// signs one, and these are compared with one another alone). In
/// memory only.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
struct First {
    ask: [u8; 32],
    answer: [u8; 32],
}

impl First {
    /// None: one of the two does not pack as a record of the wire.
    fn of(ask: &RoomAsk, answer: &RoomAnswer) -> Option<First> {
        Some(First {
            ask: hash(&pack(ask).ok()?),
            answer: hash(&pack(answer).ok()?),
        })
    }

    /// Whether `other` is ANOTHER ANSWER TO THE SAME ASK.
    fn second(&self, other: &First) -> bool {
        self.ask == other.ask && self.answer != other.answer
    }
}

/// Which of the asks that are open an answer is to.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
enum Kind {
    /// For what lies below the floor.
    Below,
    /// For a gap, or by ids alone.
    Gap,
    /// For the lines written since.
    Since,
    /// A peer's own, for what lies below the place it was asked down to.
    Lower,
    /// A peer's own, of a round of asking for the notes alone.
    Notes,
    /// A peer's own, made when it came: for what the peers before it
    /// were asked in vain.
    Came,
}

/// What the value remembers of its asking, since it was made. In memory
/// only.
#[derive(Debug, Clone, Default)]
struct Asking {
    /// The ask for what lies below the floor, with the request that
    /// `earlier` reads. It stands while the floor is where the ask ends.
    below: Option<Below>,
    /// The ask for a gap, or by ids alone.
    gap: Option<Open>,
    /// Each peer's own ask for the lines written since, made when it
    /// came, while it is open.
    since: BTreeMap<u32, RoomAsk>,
    /// Each peer's own ask for what the peers before it were asked in
    /// vain, made when it came, while it is open.
    came: BTreeMap<u32, RoomAsk>,
    /// The gaps that every peer asked left as they were: where each ends,
    /// and where it begins.
    passed: BTreeSet<(RoomKey, Option<RoomKey>)>,
    /// The ids that were asked for and that no peer asked brought.
    failed: BTreeSet<Id>,
}

/// A line as a page reads it.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Shown<'a> {
    pub id: Id,
    pub author: Account,
    /// Its time: the milliseconds, and the counter beside them.
    pub at_ms: u64,
    pub tick: u16,
    /// 0: a line of text. Else the reaction it is to the line `reply_to`
    /// names (`RoomLineSigned::reaction`).
    pub reaction: u8,
    pub text: &'a str,
    pub reply_to: Option<Id>,
    /// The image it names.
    pub image: Option<&'a RoomImage>,
    /// Something before this line is missing: it names a message the
    /// value does not know, and it is the lowest of the lines in a row
    /// that do. Never said of the lowest slot of all: what lies before
    /// that is [`HeldRoom::earlier`]'s to say.
    pub gap: bool,
}

#[derive(Debug, Clone)]
enum Slot {
    /// The line, and its end as said when it was taken.
    Line(RoomLine, Option<u64>),
    /// The delete note that holds, and its id.
    Gone(Id, RoomNote),
    Ended,
}

/// Everything a device holds of one public room. See the module.
#[derive(Debug, Clone)]
pub struct HeldRoom {
    name: RoomName,
    /// The time the room was made, as the chain says it.
    made_ms: u64,
    keep: u32,
    made_here: bool,
    /// Each with its row's number.
    slots: BTreeMap<RoomKey, (u32, Slot)>,
    /// By the note's time and the line's id: the row's number, the note's
    /// id, the note.
    marks: BTreeMap<RoomKey, (u32, Id, RoomNote)>,
    edge: Option<RoomKey>,
    floor: Option<RoomKey>,
    ceiling: Option<u64>,
    pin: Option<RoomNote>,
    // Made from those.
    /// The ceiling when the value was made or made again: where every
    /// round of asking for notes begins.
    came_with: Option<u64>,
    pinned: Pinned,
    /// A slot's place by its line's id; a mark's by its line's id and
    /// its set (true: a member's own).
    ids: BTreeMap<Id, RoomKey>,
    marked: BTreeMap<(Id, bool), RoomKey>,
    /// THE TWO SETS OF MARKS: those made by a right; and those made by a
    /// member's own delete, by their places and by their writers.
    righted: BTreeSet<RoomKey>,
    owned: BTreeSet<RoomKey>,
    own: BTreeSet<(Account, RoomKey)>,
    /// The ids of the delete notes held.
    notes: BTreeSet<Id>,
    /// The Line slots that end, by their end.
    ends: BTreeSet<(u64, RoomKey)>,
    /// The ids that Line slots name, each with how many name it; and the
    /// Line slots that none names.
    named: BTreeMap<Id, u32>,
    tips: BTreeSet<RoomKey>,
    /// The Line slots by their writers.
    wrote: BTreeSet<(Account, RoomKey)>,
    /// The highest row number in use, and the free ones under it.
    top: u32,
    free: BTreeSet<u32>,
    // In memory only.
    rates: BTreeMap<Account, Rate>,
    /// The counts of the notes written by a right, by writer
    /// (`Reception::by_right`).
    rights: BTreeMap<Account, Rate>,
    asking: Asking,
    /// None: the round of asking for notes is to begin.
    round: Option<Round>,
    /// The lowest of what the peers brought that were done in a round
    /// that ended, since the value was made or made again.
    brought: Option<u64>,
    /// How many lines were taken from each peer since it came, by its
    /// number.
    taken: BTreeMap<u32, u32>,
    /// Each peer's own ask for what lies below the place it was asked
    /// down to, from its coming on.
    down: BTreeMap<u32, Down>,
    /// THE ASKS MADE OF EACH PEER, by its number, in the window of this
    /// device's clock that is open for it. With `PEER_ASKS` of them the
    /// peer is SHUT: asked nothing until its window has passed.
    asked: BTreeMap<u32, Counted>,
    /// THE ANSWERS GIVEN TO EACH PEER, by its number, in the window of
    /// this device's clock that is open for it.
    answered: BTreeMap<u32, Counted>,
    /// THE ANSWER THAT WAITS for a writer the caller has not read, of
    /// each peer and each ask that is open for it: at most one a peer
    /// and kind of ask.
    first: BTreeMap<(u32, Kind), First>,
}

/// Under every line's place.
const FIRST: RoomKey = RoomKey {
    at_ms: 0,
    tick: 0,
    id: [0; 16],
};

impl HeldRoom {
    /// A room of which nothing is held yet, and its first row. `keep`: the
    /// most slots, and the most marks of each set. IT IS HELD TO AT LEAST
    /// 2 AND AT MOST `ROOM_KEEP`, whatever the caller says: every bound
    /// of the value is a number of `keep`, and that is what makes each
    /// of them a constant. `made_here`: this device made the room.
    /// `made_ms`: the time the room was made, as the chain says it.
    pub fn new(name: RoomName, keep: u32, made_here: bool, made_ms: u64) -> (HeldRoom, Writes) {
        let room = HeldRoom {
            name,
            made_ms,
            keep: keep.clamp(2, ROOM_KEEP),
            made_here,
            slots: BTreeMap::new(),
            marks: BTreeMap::new(),
            edge: None,
            floor: None,
            ceiling: None,
            pin: None,
            came_with: None,
            pinned: Pinned::default(),
            ids: BTreeMap::new(),
            marked: BTreeMap::new(),
            righted: BTreeSet::new(),
            owned: BTreeSet::new(),
            own: BTreeSet::new(),
            notes: BTreeSet::new(),
            ends: BTreeSet::new(),
            named: BTreeMap::new(),
            tips: BTreeSet::new(),
            wrote: BTreeSet::new(),
            top: 0,
            free: BTreeSet::new(),
            rates: BTreeMap::new(),
            rights: BTreeMap::new(),
            asking: Asking::default(),
            round: None,
            brought: None,
            taken: BTreeMap::new(),
            down: BTreeMap::new(),
            asked: BTreeMap::new(),
            answered: BTreeMap::new(),
            first: BTreeMap::new(),
        };
        let writes = Writes {
            put: vec![room.head()],
            drop: vec![],
        };
        (room, writes)
    }

    /// The value again, from the rows written for the room `name`; rows of
    /// other rooms are passed over. None: the room has no head among them,
    /// or THE ROWS ARE NOT ROWS THIS VALUE WROTE: a head that says more
    /// than a room keeps or uses; a row numbered above what the head
    /// says; two rows of one number, or of one place; a head that is not
    /// row 0, or another row that is; more slots, or more marks of a
    /// set, than the room keeps. (They are the device's own sealed rows.
    /// What is read of them is held to the value's bounds all the same:
    /// no count here is taken on a row's word.)
    pub fn from_rows(name: &RoomName, rows: impl IntoIterator<Item = RoomRow>) -> Option<HeldRoom> {
        let rows: Vec<RoomRow> = rows.into_iter().filter(|row| row.room == *name).collect();
        let head = rows.iter().find_map(|row| match &row.what {
            RoomRowWhat::Head(head) => Some(head.clone()),
            _ => None,
        })?;
        let keeps = head.keep == head.keep.clamp(2, ROOM_KEEP);
        if !keeps || head.top > head.keep.saturating_mul(3).saturating_add(2) {
            return None;
        }
        let mut numbers = BTreeSet::new();
        for row in &rows {
            let is_head = matches!(row.what, RoomRowWhat::Head(_));
            if is_head != (row.n == 0) || row.n > head.top || !numbers.insert(row.n) {
                return None;
            }
        }
        let (mut room, _) = HeldRoom::new(name.clone(), head.keep, head.made_here, head.made_ms);
        room.edge = head.edge;
        room.floor = head.floor;
        room.ceiling = head.ceiling;
        room.came_with = head.ceiling;
        room.top = head.top;
        room.free = (1..=head.top).collect();
        if let Some(note) = head.pin {
            // (A row holds what the judge accepted before it was written:
            // the pin is as the note says, and a head with a pin note
            // that says no pin, or has no id, is no head of this value.)
            let RoomNoteWhat::Pin(message) = note.note.what else {
                return None;
            };
            room.pinned = Pinned {
                at_ms: note.note.at_ms,
                tick: note.note.tick,
                note: room_note_id(&note.note).ok()?,
                message,
            };
            room.pin = Some(note);
        }
        for row in rows {
            room.free.remove(&row.n);
            match row.what {
                RoomRowWhat::Head(_) => {}
                // (One slot a line's id, and so one a place.)
                RoomRowWhat::Line(kept) => {
                    if room.ids.insert(kept.key.id, kept.key).is_some() {
                        return None;
                    }
                    room.ends.extend(kept.end.map(|end| (end, kept.key)));
                    room.line_stands(kept.key, &kept.line.line);
                    room.slots
                        .insert(kept.key, (row.n, Slot::Line(kept.line, kept.end)));
                }
                RoomRowWhat::Gone(gone) => {
                    if room.ids.insert(gone.key.id, gone.key).is_some() {
                        return None;
                    }
                    room.notes.insert(gone.note_id);
                    room.slots
                        .insert(gone.key, (row.n, Slot::Gone(gone.note_id, gone.note)));
                }
                RoomRowWhat::Ended(key) => {
                    if room.ids.insert(key.id, key).is_some() {
                        return None;
                    }
                    room.slots.insert(key, (row.n, Slot::Ended));
                }
                // (One mark of a line in each set.)
                RoomRowWhat::Mark(mark) => {
                    let set = (mark.key.id, own_delete(&mark.note));
                    if room.marked.contains_key(&set) || room.marks.contains_key(&mark.key) {
                        return None;
                    }
                    room.notes.insert(mark.note_id);
                    room.mark_stands(mark.key, &mark.note);
                    room.marks
                        .insert(mark.key, (row.n, mark.note_id, mark.note));
                }
            }
        }
        let keep = room.keep as usize;
        let marks = room.righted.len().max(room.owned.len());
        if room.slots.len() > keep || marks > keep {
            return None;
        }
        Some(room)
    }

    /// Every row of the value, by its number: what a store holds that took
    /// every [`Writes`] the value answered.
    pub fn rows(&self) -> Vec<RoomRow> {
        let mut rows = vec![self.head()];
        rows.extend(
            self.slots
                .iter()
                .map(|(key, (n, slot))| self.slot_row(key, *n, slot)),
        );
        rows.extend(
            self.marks
                .iter()
                .map(|(key, (n, note_id, note))| self.mark_row(key, *n, note_id, note)),
        );
        rows.sort_by_key(|row| row.n);
        rows
    }

    // -------------------------------------------------------------- rows

    fn row(&self, n: u32, what: RoomRowWhat) -> RoomRow {
        RoomRow {
            room: self.name.clone(),
            n,
            what,
        }
    }

    fn head(&self) -> RoomRow {
        self.row(
            0,
            RoomRowWhat::Head(RoomHead {
                keep: self.keep,
                made_here: self.made_here,
                made_ms: self.made_ms,
                edge: self.edge,
                pin: self.pin.clone(),
                top: self.top,
                floor: self.floor,
                ceiling: self.ceiling,
            }),
        )
    }

    fn slot_row(&self, key: &RoomKey, n: u32, slot: &Slot) -> RoomRow {
        let what = match slot {
            Slot::Line(line, end) => RoomRowWhat::Line(RoomKept {
                key: *key,
                line: line.clone(),
                end: *end,
            }),
            Slot::Gone(note_id, note) => RoomRowWhat::Gone(RoomGone {
                key: *key,
                note_id: *note_id,
                note: note.clone(),
            }),
            Slot::Ended => RoomRowWhat::Ended(*key),
        };
        self.row(n, what)
    }

    fn mark_row(&self, key: &RoomKey, n: u32, note_id: &Id, note: &RoomNote) -> RoomRow {
        self.row(
            n,
            RoomRowWhat::Mark(RoomGone {
                key: *key,
                note_id: *note_id,
                note: note.clone(),
            }),
        )
    }

    /// The lowest free row number.
    fn number(&mut self) -> u32 {
        match self.free.pop_first() {
            Some(n) => n,
            None => {
                self.top += 1;
                self.top
            }
        }
    }

    /// A row is dropped and its number is free.
    fn release(&mut self, n: u32, writes: &mut Writes) {
        writes.dropped(n);
        if n < self.top {
            self.free.insert(n);
            return;
        }
        self.top -= 1;
        while self.free.remove(&self.top) {
            self.top -= 1;
        }
    }

    /// The head is written when it is not what it was before the call.
    fn close(&self, head: RoomRow, mut writes: Writes) -> Writes {
        let now = self.head();
        if now != head {
            writes.put(now);
        }
        writes
    }

    // ------------------------------------------------- slots and marks

    /// A slot stands at `key`, as row `n`: new, or in the place of what
    /// stood there.
    fn put_slot(&mut self, key: RoomKey, n: u32, slot: Slot, writes: &mut Writes) {
        writes.put(self.slot_row(&key, n, &slot));
        self.slots.insert(key, (n, slot));
    }

    /// A slot leaves, whatever it is: nothing of it stays.
    fn remove_slot(&mut self, key: &RoomKey, writes: &mut Writes) {
        let Some((n, slot)) = self.slots.remove(key) else {
            return;
        };
        self.ids.remove(&key.id);
        match slot {
            Slot::Line(line, end) => {
                self.ends.extend_remove(end, key);
                self.line_left(*key, &line.line);
            }
            Slot::Gone(note_id, _) => {
                self.notes.remove(&note_id);
            }
            Slot::Ended => {}
        }
        self.release(n, writes);
    }

    /// A Line slot stands at `key`: it is its writer's, what it names is
    /// named once more, and it is a line that none names unless a held
    /// line names it.
    fn line_stands(&mut self, key: RoomKey, line: &RoomLineSigned) {
        self.wrote.insert((line.author, key));
        if !self.named.contains_key(&key.id) {
            self.tips.insert(key);
        }
        for parent in &line.parents {
            *self.named.entry(*parent).or_default() += 1;
            if let Some(at) = self.ids.get(parent) {
                self.tips.remove(at);
            }
        }
    }

    /// The Line slot at `key` is a line no longer (it left, was taken
    /// back, or ended): its writer has one less, what it named is named
    /// once less, and a held line that none names now is one of those
    /// again.
    fn line_left(&mut self, key: RoomKey, line: &RoomLineSigned) {
        self.wrote.remove(&(line.author, key));
        self.tips.remove(&key);
        for parent in &line.parents {
            let Some(count) = self.named.get_mut(parent) else {
                continue;
            };
            *count -= 1;
            if *count > 0 {
                continue;
            }
            self.named.remove(parent);
            let at = self.ids.get(parent).copied();
            if let Some(at) = at.filter(|at| matches!(self.slots.get(at), Some((_, Slot::Line(..))))) {
                self.tips.insert(at);
            }
        }
    }

    fn remove_mark(&mut self, key: &RoomKey, writes: &mut Writes) {
        if let Some((n, note_id, note)) = self.marks.remove(key) {
            self.marked.remove(&(key.id, own_delete(&note)));
            self.notes.remove(&note_id);
            self.righted.remove(key);
            self.owned.remove(key);
            self.own.remove(&(note.note.author, *key));
            self.release(n, writes);
        }
    }

    /// A mark stands at `key`: it is of the set its note says.
    fn mark_stands(&mut self, key: RoomKey, note: &RoomNote) {
        let own = own_delete(note);
        self.marked.insert((key.id, own), key);
        if own {
            self.owned.insert(key);
            self.own.insert((note.note.author, key));
        } else {
            self.righted.insert(key);
        }
    }

    /// The mark that leaves for one more of its set, where the set is
    /// full. `own`: the writer of a member's own delete, and then that
    /// writer's oldest, or the oldest of all where it has none; none: a
    /// note by a right, and the oldest of those.
    fn mark_leaves(&self, own: Option<Account>) -> Option<RoomKey> {
        let keep = self.keep as usize;
        let Some(writer) = own else {
            return self.righted.first().copied().filter(|_| self.righted.len() >= keep);
        };
        let its = (writer, FIRST)..=(writer, RoomKey::LAST);
        let its = self.own.range(its).next().map(|(_, key)| *key);
        let oldest = its.or_else(|| self.owned.first().copied());
        oldest.filter(|_| self.owned.len() >= keep)
    }

    /// Whether one more mark may stand at `key`, in the set that `own`
    /// says: above the edge, and not older than the one that would leave
    /// for it (it would leave as it comes).
    fn mark_fits(&self, key: &RoomKey, own: Option<Account>) -> bool {
        !self.edge.is_some_and(|edge| *key <= edge)
            && !self.mark_leaves(own).is_some_and(|leaves| *key < leaves)
    }

    /// A mark stands at `key`; where its set is full, one leaves for it.
    fn put_mark(&mut self, key: RoomKey, note_id: Id, note: RoomNote, writes: &mut Writes) {
        let own = own_delete(&note).then_some(note.note.author);
        if let Some(leaves) = self.mark_leaves(own) {
            self.remove_mark(&leaves, writes);
        }
        let n = self.number();
        writes.put(self.mark_row(&key, n, &note_id, &note));
        self.notes.insert(note_id);
        self.mark_stands(key, &note);
        self.marks.insert(key, (n, note_id, note));
    }

    /// The edge rises to `key`, and the marks it passes leave. (It never
    /// moves back: what calls this hands in a place above the edge. Every
    /// slot the bound may drop stands above it, and so does a line that is
    /// older than the oldest of a full value and not under the edge.)
    fn raise_edge(&mut self, key: RoomKey, writes: &mut Writes) {
        self.edge = Some(key);
        while let Some(mark) = self
            .marks
            .keys()
            .next()
            .copied()
            .filter(|mark| *mark <= key)
        {
            self.remove_mark(&mark, writes);
        }
    }

    /// The oldest slot that the bound may drop: never the pinned line's.
    fn oldest_unpinned(&self) -> Option<RoomKey> {
        self.slots
            .keys()
            .find(|key| Some(key.id) != self.pinned.message)
            .copied()
    }

    /// The lines whose end has come are lines no longer: their slots stay,
    /// bare.
    fn end_lines(&mut self, now_ms: u64, writes: &mut Writes) {
        while let Some((end, key)) = self.ends.first().copied().filter(|(end, _)| *end <= now_ms) {
            self.ends.remove(&(end, key));
            let Some((n, was)) = self.slots.remove(&key) else {
                continue;
            };
            if let Slot::Line(line, _) = was {
                self.line_left(key, &line.line);
            }
            self.put_slot(key, n, Slot::Ended, writes);
        }
    }

    /// The line that was pinned is pinned no longer. A slot at or under
    /// the edge stood there for the pin alone: it leaves now, whatever it
    /// is, and the edge holds it out from then on.
    fn unpinned(&mut self, was: Id, writes: &mut Writes) {
        let under = |key: &RoomKey| self.edge.is_some_and(|edge| *key <= edge);
        if let Some(key) = self.ids.get(&was).copied().filter(under) {
            self.remove_slot(&key, writes);
        }
    }

    // ---------------------------------------------------------- taking in

    /// The room this value is of.
    pub fn name(&self) -> &RoomName {
        &self.name
    }

    /// The time the room this value is of was made.
    pub fn made_ms(&self) -> u64 {
        self.made_ms
    }

    /// A ROOM OF THIS NAME WAS MADE AT ANOTHER TIME: it is not this one.
    /// The value of that room, of which nothing is held yet, and what to
    /// write: its head in the place of this one's, and every other row of
    /// this value dropped.
    pub fn another(&self, keep: u32, made_here: bool, made_ms: u64) -> (HeldRoom, Writes) {
        let (room, mut writes) = HeldRoom::new(self.name.clone(), keep, made_here, made_ms);
        let slots = self.slots.values().map(|(n, _)| *n);
        let marks = self.marks.values().map(|(n, ..)| *n);
        writes.drop = slots.chain(marks).collect();
        (room, writes)
    }

    /// Whether `by` was read for this room, as it was made, and for a
    /// record dated `at_ms`.
    fn read_for(&self, by: &Writer, at_ms: u64) -> bool {
        by.room == self.name && by.made_ms == self.made_ms && by.at_ms == at_ms
    }

    fn judged<R>(
        &self,
        by: &Writer,
        arrival: Arrival,
        now_ms: u64,
        seen: bool,
        author: Account,
        judge: impl FnOnce(&Reception) -> R,
    ) -> R {
        judge(&Reception {
            room: Room {
                name: &self.name,
                admins_only: by.admins_only,
                wait_ms: by.wait_ms,
                timer: by.timer,
                every_ms: by.every_ms,
                work: by.work,
            },
            key: &by.key,
            replaced_ms: by.replaced_ms,
            set_ms: by.set_ms,
            standing: by.standing,
            arrival,
            now_ms,
            seen,
            rate: self.rates.get(&author).copied().unwrap_or_default(),
            by_right: self.rights.get(&author).copied().unwrap_or_default(),
        })
    }

    /// Whether what a live line or note would count in can be kept: its
    /// writer is on account there, or a place is free once the writers
    /// with nothing on account are let go. `taken`: the judge's word,
    /// with the writer's two counts as they stand after it: the one that
    /// is not what the value keeps is the one that moved.
    fn has_rate(&mut self, writer: Account, by: &Writer, taken: &Accepted, now_ms: u64) -> bool {
        if taken.arrival != Arrival::Live {
            return true;
        }
        // (Which of the two counts moved; a note by a right moves its own.)
        let by_right = self.rights.get(&writer).copied().unwrap_or_default() != taken.by_right;
        let (kept, every) = match by_right {
            true => (&mut self.rights, ROOM_RATE_EVERY_MS),
            false => (&mut self.rates, rate_interval(by.every_ms)),
        };
        if kept.contains_key(&writer) || kept.len() < ROOM_RATES {
            return true;
        }
        kept.retain(|_, rate| rate.on_account(now_ms, every) > 0);
        kept.len() < ROOM_RATES
    }

    /// Whether one more line of `writer` dated `at_ms`, or one more mark
    /// of a delete of its own, leaves the lines and such marks that stand
    /// of it WITHIN ITS RATE BY THEIR OWN DATES: in no stretch of time
    /// more than `ROOM_RATE_BURST` and one for each interval of the
    /// stretch. No clock is read.
    ///
    /// (With its lines in order, the k-th dated t(k), the rule is that no
    /// t(i) - i * interval is more than a burst less one, times the
    /// interval, over that of a later line. Only a pair with the new line
    /// between its two, or as one of them, can be new.)
    pub(crate) fn within_rate(&self, writer: Account, at_ms: u64, every_ms: u64) -> bool {
        let every = i128::from(rate_interval(every_ms).max(1));
        let its = || (writer, FIRST)..=(writer, RoomKey::LAST);
        let stands = self.wrote.range(its()).chain(self.own.range(its()));
        let mut dates: Vec<u64> = stands.map(|(_, key)| key.at_ms).collect();
        dates.sort_unstable();
        let place = dates.partition_point(|date| *date <= at_ms);
        dates.insert(place, at_ms);
        let level = |k: usize| i128::from(dates[k]) - k as i128 * every;
        let high = (0..=place).map(level).max();
        let low = (place..dates.len()).map(level).min();
        let burst = i128::from(ROOM_RATE_BURST) - 1;
        !high
            .zip(low)
            .is_some_and(|(high, low)| high - low > burst * every)
    }

    /// THE EARLIEST DATE AT WHICH THE RATE ADMITS ONE MORE LINE OF
    /// `writer`, at or after `from_ms`, BY THE DATES of its lines and of
    /// the marks of its own deletes that the value holds (`every_ms`:
    /// the room's interval now). It is the rule a device that comes
    /// later holds history to ([`Why::PastRate`]): a writer that dates
    /// every line of its own so has them all taken there, whatever
    /// order they are given in (of lines that stand within the rate
    /// together, any part does). No clock is read.
    ///
    /// (Its lines in order, the new one stands at one PLACE among them:
    /// after those dated up to its own date. At a place it is dated no
    /// earlier than the line before it, and than a burst less one of
    /// intervals under the highest level before it lets it; and the
    /// lines after it, each one place on for it, must stand within the
    /// rate after it and after those before it. The earliest place at
    /// which that holds is the answer; as the newest of all it always
    /// does.)
    pub fn admits(&self, writer: Account, from_ms: u64, every_ms: u64) -> u64 {
        let every = i128::from(rate_interval(every_ms).max(1));
        let burst = i128::from(ROOM_RATE_BURST) - 1;
        let its = || (writer, FIRST)..=(writer, RoomKey::LAST);
        let stands = self.wrote.range(its()).chain(self.own.range(its()));
        let mut dates: Vec<u64> = stands.map(|(_, key)| key.at_ms).collect();
        dates.sort_unstable();
        let level = |k: usize| i128::from(dates[k]) - k as i128 * every;
        // The highest level before each place, and the lowest from it on.
        let mut high: Vec<Option<i128>> = vec![None; dates.len() + 1];
        for k in 0..dates.len() {
            high[k + 1] = high[k].max(Some(level(k)));
        }
        let mut low: Vec<Option<i128>> = vec![None; dates.len() + 1];
        for k in (0..dates.len()).rev() {
            low[k] = Some(low[k + 1].map_or(level(k), |low| low.min(level(k))));
        }
        let from = i128::from(from_ms);
        let said = |at: i128| u64::try_from(at).unwrap_or(u64::MAX);
        for place in dates.partition_point(|date| *date <= from_ms)..=dates.len() {
            let after = place.checked_sub(1).map_or(from, |k| i128::from(dates[k]));
            let rated = high[place].map_or(from, |high| high + (place as i128 - burst) * every);
            let at = from.max(after).max(rated);
            // (The newest of all.)
            let Some(low) = low[place] else {
                return said(at);
            };
            let own = at - place as i128 * every;
            let highest = high[place].map_or(own, |high| high.max(own));
            if at < i128::from(dates[place]) && highest - (low - every) <= burst * every {
                return said(at);
            }
        }
        from_ms
    }

    /// Kept: and what came live costs its writer its rate (`taken`: as the
    /// judge said its rates are after this one). History costs nothing and
    /// takes no place on account.
    fn charged(&mut self, writer: Account, taken: &Accepted) -> Outcome {
        if taken.arrival == Arrival::Live {
            if taken.rate != Rate::default() {
                self.rates.insert(writer, taken.rate);
            }
            if taken.by_right != Rate::default() {
                self.rights.insert(writer, taken.by_right);
            }
        }
        Outcome::Kept
    }

    /// How many writers are on account just now: at most `ROOM_RATES`.
    pub fn on_account(&self) -> usize {
        self.rates.len()
    }

    /// The time is `now_ms`: the lines whose end has come are removed.
    /// (Every taking call does this first.)
    pub fn at(&mut self, now_ms: u64) -> Writes {
        let head = self.head();
        let mut writes = Writes::default();
        self.end_lines(now_ms, &mut writes);
        self.close(head, writes)
    }

    /// WHAT THE VALUE HOLDS OF ONE WRITER IS DROPPED: the chain says that
    /// `author` is banned from the room, has left it or was removed.
    /// Every line of that account leaves, whatever it is to the room (the
    /// pinned line too: a page reads the pin's id and no line), and its
    /// slot is free. Its own deletes stay as they are held. See the
    /// module.
    pub fn wipe(&mut self, author: Account) -> Writes {
        let head = self.head();
        let mut writes = Writes::default();
        let its = self.wrote.range((author, FIRST)..=(author, RoomKey::LAST));
        let lines: Vec<RoomKey> = its.map(|(_, key)| *key).collect();
        for key in lines {
            self.remove_slot(&key, &mut writes);
        }
        self.close(head, writes)
    }

    /// A line reached this device AS IT WAS WRITTEN, FOR THIS ROOM: over
    /// this room's link, whatever room the line itself names (one signed
    /// for another room is dropped by the judge). `by`: what the caller
    /// read of its author in this room for the line's own date
    /// ([`Writer`]). (What was written before comes in an answer to an
    /// ask of this value, and by no other door:
    /// [`HeldRoom::take_answer`]. A line dated in the past that comes by
    /// itself is out of its time, by the judge.)
    pub fn take_line(&mut self, line: &RoomLine, by: &Writer, now_ms: u64) -> Took {
        self.line_taken(line, by, Arrival::Live, now_ms)
    }

    /// A note on a message reached this device as it was written, for
    /// this room: the same.
    pub fn take_note(&mut self, note: &RoomNote, by: &Writer, now_ms: u64) -> Took {
        self.note_taken(note, by, Arrival::Live, now_ms)
    }

    /// FOR THE CHECKS ALONE: a line that a device is to hold as one it
    /// took before, with no ask and no answer.
    #[cfg(test)]
    pub fn take_line_as(
        &mut self,
        line: &RoomLine,
        by: &Writer,
        arrival: Arrival,
        now_ms: u64,
    ) -> Took {
        self.line_taken(line, by, arrival, now_ms)
    }

    /// For the checks alone: the same of a note.
    #[cfg(test)]
    pub fn take_note_as(
        &mut self,
        note: &RoomNote,
        by: &Writer,
        arrival: Arrival,
        now_ms: u64,
    ) -> Took {
        self.note_taken(note, by, arrival, now_ms)
    }

    fn line_taken(
        &mut self,
        line: &RoomLine,
        by: &Writer,
        arrival: Arrival,
        now_ms: u64,
    ) -> Took {
        let head = self.head();
        let mut writes = Writes::default();
        self.end_lines(now_ms, &mut writes);
        let what = self.line_in(line, by, arrival, None, now_ms, &mut writes);
        // (A line handed in by itself is in its order: it came as it was
        // written.)
        if let Some(id) = room_line_id(&line.line)
            .ok()
            .filter(|_| what == Outcome::Kept)
        {
            self.reached(RoomKey::of(&line.line, id));
        }
        Took {
            what,
            pass_on: arrival == Arrival::Live && what == Outcome::Kept,
            writes: self.close(head, writes),
        }
    }

    fn note_taken(
        &mut self,
        note: &RoomNote,
        by: &Writer,
        arrival: Arrival,
        now_ms: u64,
    ) -> Took {
        let head = self.head();
        let mut writes = Writes::default();
        self.end_lines(now_ms, &mut writes);
        let what = self.note_in(note, by, arrival, now_ms, &mut writes);
        Took {
            what,
            pass_on: arrival == Arrival::Live && what == Outcome::Kept,
            writes: self.close(head, writes),
        }
    }

    /// `from`: the peer in whose answer the line came; none: it came by
    /// itself.
    fn line_in(
        &mut self,
        line: &RoomLine,
        by: &Writer,
        arrival: Arrival,
        from: Option<u32>,
        now_ms: u64,
        writes: &mut Writes,
    ) -> Outcome {
        let author = line.line.author;
        if !self.read_for(by, line.line.at_ms) {
            return Outcome::Left(Why::ReadForAnother);
        }
        let id = room_line_id(&line.line);
        let held = id
            .as_ref()
            .ok()
            .and_then(|id| self.ids.get(id))
            .and_then(|key| self.slots.get(key))
            .map(|(_, slot)| slot);
        let seen = matches!(held, Some(Slot::Line(..) | Slot::Ended));
        let taken_back = matches!(held, Some(Slot::Gone(..)));
        let judged = self.judged(by, arrival, now_ms, seen, author, |at| judge_line(line, at));
        let (taken, id) = match (judged, id) {
            (Judged::Dropped(why), _) => return Outcome::Dropped(why),
            // (An accepted line has an id.)
            (Judged::Accepted(_), Err(why)) => return Outcome::Dropped(Dropped::Unsigned(why)),
            (Judged::Accepted(taken), Ok(id)) => (taken, id),
        };
        let key = RoomKey::of(&line.line, id);
        let marks = [false, true].map(|own| self.marked.get(&(id, own)).copied());
        let marks = marks.into_iter().flatten();
        if taken_back || marks.clone().any(|mark| mark.time() >= key.time()) {
            return Outcome::Left(Why::TakenBack);
        }
        if self.edge.is_some_and(|edge| key <= edge) {
            return Outcome::Left(Why::BeyondKept);
        }
        // History is held to its writer's rate by the lines' own dates.
        let history = taken.arrival == Arrival::History;
        if history && !self.within_rate(author, key.at_ms, by.every_ms) {
            return Outcome::Left(Why::PastRate);
        }
        // The slot that leaves for this one, where the value is full: the
        // oldest but the pinned line's, and never the pinned line itself.
        let full = self.slots.len() >= self.keep as usize;
        let oldest = self.oldest_unpinned().filter(|_| full);
        let pinned = self.pinned.message == Some(id);
        if !pinned && oldest.is_some_and(|oldest| key < oldest) {
            // (It would be the one to leave: the bound drops it as it comes.)
            self.raise_edge(key, writes);
            return Outcome::Left(Why::BeyondKept);
        }
        if !self.has_rate(author, by, &taken, now_ms) {
            return Outcome::Left(Why::Busy);
        }
        // Of one peer no more lines are taken than the value keeps.
        if let Some(from) = from {
            if self.spent(from) {
                return Outcome::Left(Why::Enough);
            }
            *self.taken.entry(from).or_default() += 1;
        }
        if let Some(oldest) = oldest {
            self.remove_slot(&oldest, writes);
            self.raise_edge(oldest, writes);
        }
        // (A delete dated before its line took back nothing: its mark goes.)
        for mark in marks {
            self.remove_mark(&mark, writes);
        }
        let end = line_end(&line.line, by.timer);
        self.ends.extend(end.map(|end| (end, key)));
        self.ids.insert(id, key);
        self.line_stands(key, &line.line);
        let n = self.number();
        self.put_slot(key, n, Slot::Line(line.clone(), end), writes);
        self.charged(author, &taken)
    }

    fn note_in(
        &mut self,
        note: &RoomNote,
        by: &Writer,
        arrival: Arrival,
        now_ms: u64,
        writes: &mut Writes,
    ) -> Outcome {
        let author = note.note.author;
        if !self.read_for(by, note.note.at_ms) {
            return Outcome::Left(Why::ReadForAnother);
        }
        let id = room_note_id(&note.note);
        let is_pin = |id: &Id| self.pin.is_some() && self.pinned.note == *id;
        let seen = id
            .as_ref()
            .is_ok_and(|id| self.notes.contains(id) || is_pin(id));
        let believed = self.judged(by, arrival, now_ms, seen, author, |at| believe_note(note, at));
        let believed = match believed {
            Ok(believed) => believed,
            Err(why) => return Outcome::Dropped(why),
        };
        let (taken, id) = (believed.taken(), believed.id());
        // NEWER: the later time, and of two of one time the larger id.
        let (at_ms, tick) = (note.note.at_ms, note.note.tick);
        let newer = |held: &RoomNote, held_id: &Id| {
            (at_ms, tick, id) > (held.note.at_ms, held.note.tick, *held_id)
        };
        // What the note changes, if it changes anything.
        enum Change {
            Pin(Pinned),
            /// The slot of the line it takes back.
            Slot(RoomKey),
            /// The mark it makes, and those it takes the place of.
            Mark(RoomKey, [Option<RoomKey>; 2]),
        }
        let change = match &note.note.what {
            RoomNoteWhat::Pin(_) => {
                let mut next = self.pinned;
                if !next.take(&believed) {
                    return Outcome::Left(Why::Older);
                }
                Change::Pin(next)
            }
            RoomNoteWhat::Delete(RoomDelete { id: line, .. }) => {
                if self.notes.contains(line) || is_pin(line) {
                    return Outcome::Left(Why::NotALine);
                }
                let slot = self
                    .ids
                    .get(line)
                    .and_then(|key| Some((*key, &self.slots.get(key)?.1)));
                match slot {
                    Some((_, Slot::Ended)) => return Outcome::Left(Why::LineEnded),
                    Some((key, Slot::Line(..))) if (at_ms, tick) < key.time() => {
                        return Outcome::Left(Why::BeforeItsLine)
                    }
                    Some((_, Slot::Gone(held, of))) if !newer(of, held) => {
                        return Outcome::Left(Why::Older)
                    }
                    // A SLOT has the line: it turns to Gone in place.
                    Some((key, _)) => Change::Slot(key),
                    // NO SLOT has it: what is known of the delete is a mark.
                    None => {
                        let key = RoomKey {
                            at_ms,
                            tick,
                            id: *line,
                        };
                        // Each set keeps its own note of a line: of two
                        // of one kind, the newer.
                        let own = own_delete(note);
                        let held = self.marked.get(&(*line, own)).copied();
                        let holds = held.and_then(|held| self.marks.get(&held));
                        if holds.is_some_and(|(_, held, of)| !newer(of, held)) {
                            return Outcome::Left(Why::Older);
                        }
                        // (Two notes of one line that are dated alike, one
                        // of each kind, have one place: the one by a right
                        // has it.)
                        let other = self.marked.get(&(*line, !own)).copied();
                        let other = other.filter(|other| *other == key);
                        if own && other.is_some() {
                            return Outcome::Left(Why::Older);
                        }
                        let writer = own.then_some(author);
                        if held.is_none() && !self.mark_fits(&key, writer) {
                            return Outcome::Left(Why::BeyondKept);
                        }
                        // In an answer, a member's own is held to its
                        // writer's rate by its own date.
                        let history = taken.arrival == Arrival::History;
                        let more = own && held.is_none() && history;
                        if more && !self.within_rate(author, at_ms, by.every_ms) {
                            return Outcome::Left(Why::PastRate);
                        }
                        Change::Mark(key, [held, other])
                    }
                }
            }
        };
        if !self.has_rate(author, by, &taken, now_ms) {
            return Outcome::Left(Why::Busy);
        }
        match change {
            Change::Pin(next) => {
                let was = std::mem::replace(&mut self.pinned, next).message;
                self.pin = Some(note.clone());
                if let Some(was) = was.filter(|was| Some(*was) != next.message) {
                    self.unpinned(was, writes);
                }
            }
            Change::Slot(key) => {
                if let Some((n, was)) = self.slots.remove(&key) {
                    match was {
                        Slot::Line(line, end) => {
                            self.ends.extend_remove(end, &key);
                            self.line_left(key, &line.line);
                        }
                        Slot::Gone(held, _) => {
                            self.notes.remove(&held);
                        }
                        Slot::Ended => {}
                    }
                    self.notes.insert(id);
                    self.put_slot(key, n, Slot::Gone(id, note.clone()), writes);
                }
            }
            Change::Mark(key, held) => {
                for held in held.into_iter().flatten() {
                    self.remove_mark(&held, writes);
                }
                self.put_mark(key, id, note.clone(), writes);
            }
        }
        self.charged(author, &taken)
    }

    // ------------------------------------------------------------ writing

    /// What a line written on this device at `now_ms` carries: its time
    /// and the lines it names. See the module. (The caller hands the time
    /// in first, [`HeldRoom::at`], and takes the line it made like any
    /// other, [`HeldRoom::take_line`].)
    pub fn to_write(&self, now_ms: u64) -> Writing {
        // Everything not dated later than this device's clock.
        let upto = RoomKey {
            at_ms: now_ms,
            ..RoomKey::LAST
        };
        // The time: the clock's; after the newest slot of this very
        // millisecond, if one stands there.
        let newest = self.slots.range(..=upto).next_back().map(|(key, _)| *key);
        let (at_ms, tick) = match newest.filter(|newest| newest.at_ms == now_ms) {
            None => (now_ms, 0),
            Some(newest) if newest.tick < u16::MAX => (now_ms, newest.tick + 1),
            // (65536 lines of one millisecond: the next millisecond.)
            Some(_) => (now_ms.saturating_add(1), 0),
        };
        // The lines no held line names, the newest first: those a page
        // reads now.
        let reads = |key: &&RoomKey| match self.slots.get(*key) {
            Some((_, Slot::Line(_, end))) => !end.is_some_and(|end| end <= now_ms),
            _ => false,
        };
        let tips = self.tips.range(..=upto).rev().filter(reads);
        let mut parents: Vec<Id> = tips.take(MAX_ROOM_PARENTS).map(|key| key.id).collect();
        parents.sort_unstable();
        Writing {
            at_ms,
            tick,
            parents,
        }
    }

    /// WHAT A DELETE WRITTEN ON THIS DEVICE AT `now_ms` CARRIES, by
    /// `author`, of the line `id`. ITS TIME IS THE DEVICE'S CLOCK, AND
    /// NEVER BEFORE THE LINE'S OWN: where the value holds the line and
    /// the line is dated after the clock, the note carries the line's
    /// time, its counter with it. WHERE THE LINE IS HELD AND IS
    /// `author`'S OWN, the note shows it to be (`RoomDelete::signed`): a
    /// member's own delete. Of any other line, and of one the value does
    /// not hold, it shows nothing: a delete by a right, dated by the
    /// clock. See the module.
    pub fn to_delete(&self, now_ms: u64, author: Account, id: Id) -> Noting {
        let held = self.ids.get(&id).and_then(|key| Some((key, &self.slots.get(key)?.1)));
        let (time, signed) = match held {
            Some((key, Slot::Line(line, _))) => {
                let own = line.line.author == author;
                let signed = room_line_signed(&line.line).ok().filter(|_| own);
                (key.time().max((now_ms, 0)), signed)
            }
            _ => ((now_ms, 0), None),
        };
        Noting {
            at_ms: time.0,
            tick: time.1,
            what: RoomNoteWhat::Delete(RoomDelete { id, signed }),
        }
    }

    /// WHAT A PIN NOTE WRITTEN ON THIS DEVICE AT `now_ms` CARRIES:
    /// `message` is the pinned one (none: nothing is pinned). ITS TIME IS
    /// THE DEVICE'S CLOCK, AND AFTER THE PIN NOTE THAT HOLDS: where that
    /// one is dated at the clock's time or later (its writer's clock is
    /// ahead, or it was written in this very millisecond), the note
    /// stands at the next counter after it. See the module.
    pub fn to_pin(&self, now_ms: u64, message: Option<Id>) -> Noting {
        let held = (self.pinned.at_ms, self.pinned.tick);
        let time = match self.pin.is_some() && held >= (now_ms, 0) {
            false => (now_ms, 0),
            true if held.1 < u16::MAX => (held.0, held.1 + 1),
            true => (held.0.saturating_add(1), 0),
        };
        Noting {
            at_ms: time.0,
            tick: time.1,
            what: RoomNoteWhat::Pin(message),
        }
    }

    // ---------------------------------------------------------- the floor

    /// A line at `key` was taken in its order: the floor is there, or
    /// below.
    fn reached(&mut self, key: RoomKey) {
        if !self.floor.is_some_and(|floor| floor <= key) {
            self.floor = Some(key);
        }
    }

    /// Whether a slot at `key` stands apart: below the floor.
    fn apart(&self, key: &RoomKey) -> bool {
        !self.floor.is_some_and(|floor| floor <= *key)
    }

    /// The slots that do not stand apart, as [`HeldRoom::walk`] gives
    /// them.
    fn in_order(&self, now_ms: u64) -> impl Iterator<Item = (&RoomKey, Option<&RoomLine>, bool)> {
        self.walk(now_ms)
            .filter(move |(key, _, _)| !self.apart(key))
    }

    // ------------------------------------------------- what a page reads

    fn known(&self, id: &Id) -> bool {
        self.ids.contains_key(id) || self.marks_of(id).next().is_some()
    }

    /// The marks that name the line `id`: at most one of each set.
    fn marks_of(&self, id: &Id) -> impl Iterator<Item = &(u32, Id, RoomNote)> {
        let both = self.marked.range((*id, false)..=(*id, true));
        both.filter_map(|(_, key)| self.marks.get(key))
    }

    /// Every slot, the oldest first: its place; its line, if it is one
    /// that has not ended at `now_ms`; and whether that line NAMES A
    /// MESSAGE THE VALUE DOES NOT KNOW (no slot and no mark has it).
    ///
    /// With the edge set, the lowest slots up to the first line that
    /// names only known messages name nothing by this: what they name and
    /// the value does not know is what its own bound dropped.
    fn walk(&self, now_ms: u64) -> impl Iterator<Item = (&RoomKey, Option<&RoomLine>, bool)> {
        let mut dropped_below = self.edge.is_some();
        self.slots.iter().map(move |(key, (_, slot))| {
            let line = match slot {
                Slot::Line(line, end) if !end.is_some_and(|end| end <= now_ms) => Some(line),
                _ => None,
            };
            let names = line.is_some_and(|line| line.line.parents.iter().any(|id| !self.known(id)));
            dropped_below &= line.is_none() || names;
            (key, line, names && !dropped_below)
        })
    }

    /// The room's lines at `now_ms`, in order. A line that was taken back
    /// or has ended is not there. SOMETHING IS MISSING before a line (its
    /// `gap`) that is the lowest of a row of lines that name unknown
    /// messages, and before the first line above what stands apart.
    pub fn lines(&self, now_ms: u64) -> Vec<Shown<'_>> {
        // Whether a slot stands below, and whether it is a line that names
        // an unknown message too.
        let mut below = None;
        // Slots stand apart below, and no line said so yet.
        let mut over_apart = false;
        let mut shown = vec![];
        for (key, line, names) in self.walk(now_ms) {
            let apart = self.apart(key);
            if let Some(line) = line {
                shown.push(Shown {
                    id: key.id,
                    author: line.line.author,
                    at_ms: key.at_ms,
                    tick: key.tick,
                    reaction: line.line.reaction,
                    text: &line.line.text,
                    reply_to: line.line.reply_to,
                    image: line.line.image.as_ref(),
                    gap: (names && below == Some(false)) || (over_apart && !apart),
                });
                over_apart &= apart;
            }
            over_apart |= apart;
            below = Some(names);
        }
        shown
    }

    /// The pinned message's id, and its line if the value holds it at
    /// `now_ms`; none: nothing is pinned.
    pub fn pin(&self, now_ms: u64) -> Option<(Id, Option<Shown<'_>>)> {
        let id = self.pinned.message?;
        let line = self.lines(now_ms).into_iter().find(|line| line.id == id);
        Some((id, line))
    }

    /// What lies below the floor (`crate::room::earlier`).
    /// `peers`: the peers there are to ask. WHILE EVERY ONE OF THEM IS
    /// SHUT (by its count, or by its word: [`HeldRoom::refused`]) the
    /// word is neither "more" nor "nothing earlier" but NOT NOW, with
    /// the earliest time of this device's clock at which one of them is
    /// asked again ([`HeldRoom::again`]). Nothing here asks at that
    /// time: the caller does, at its next event after it.
    pub fn earlier(&self, peers: u32, now_ms: u64, wait_ms: u64) -> Earlier {
        let known = Before {
            missing: !self.missing(now_ms).is_empty(),
            made_here: self.made_here,
            peers,
            asked: self.request().map(Below::asked),
            not_kept: self.edge.is_some(),
            again_ms: self.again_ms(peers, now_ms),
        };
        earlier(&known, now_ms, wait_ms)
    }

    /// Where every peer numbered under `peers` is shut: the earliest
    /// time at which one of them is asked again, which is one window
    /// after its window began ([`HeldRoom::again`] reads the same, and a
    /// clock that went back as it does). None: one of them may be asked
    /// now, or there is none.
    fn again_ms(&self, peers: u32, now_ms: u64) -> Option<u64> {
        let mut earliest: Option<u64> = None;
        for from in 0..peers.min(ROOM_ASK_PEERS) {
            let asked = self.asked.get(&from).filter(|asked| asked.count >= PEER_ASKS)?;
            let ends = asked.began_ms.min(now_ms).saturating_add(ROOM_ANSWER_WINDOW_MS);
            earliest = Some(earliest.map_or(ends, |at| at.min(ends)));
        }
        earliest
    }

    // ---------------------------------------------------------- asking

    /// The ids that lines name and the value does not know (as `walk`
    /// says), each once, in the order of the ids. Not what a line that
    /// stands apart names.
    fn missing(&self, now_ms: u64) -> Vec<Id> {
        let mut ids: BTreeSet<Id> = BTreeSet::new();
        for (_, line, names) in self.in_order(now_ms) {
            if let Some(line) = line.filter(|_| names) {
                ids.extend(line.line.parents.iter().filter(|id| !self.known(id)));
            }
        }
        ids.into_iter().collect()
    }

    /// The request for what lies below the floor, while the floor is
    /// where its ask ends: one made for another floor counts no more.
    fn request(&self) -> Option<&Below> {
        let floor = self.floor.unwrap_or(RoomKey::LAST);
        let stands = |open: &Open| open.ask.range.is_some_and(|range| range.before == floor);
        self.asking.below.as_ref().filter(|below| stands(&below.open))
    }

    /// Every gap, the oldest first: from the slot below the lowest of the
    /// lines in a row that name unknown messages, up to that line. None
    /// among what stands apart, nor between that and the floor.
    fn gaps(&self, now_ms: u64) -> Vec<RoomRange> {
        let mut below: Option<(RoomKey, bool)> = None;
        let mut gaps = vec![];
        for (key, _, names) in self.in_order(now_ms) {
            if let Some((after, false)) = below.filter(|_| names) {
                gaps.push(RoomRange {
                    after: Some(after),
                    before: *key,
                });
            }
            below = Some((*key, names));
        }
        gaps
    }

    /// Which of the asks that are open `ask` is for peer `from`; none: no
    /// answer of that peer to it is waited for.
    fn opened(&self, ask: &RoomAsk, from: u32) -> Option<Kind> {
        // (The request is open for the peers it was sent to: not for one
        // that is followed down by itself.)
        let below = self.asking.below.as_ref();
        if below.is_some_and(|below| below.open.ask == *ask && below.sent() & bit(from) != 0) {
            return Some(Kind::Below);
        }
        if self.asking.gap.as_ref().is_some_and(|open| open.waits(ask, from)) {
            return Some(Kind::Gap);
        }
        if self.asking.since.get(&from) == Some(ask) {
            return Some(Kind::Since);
        }
        if self.asking.came.get(&from) == Some(ask) {
            return Some(Kind::Came);
        }
        if self.down.get(&from).is_some_and(|down| down.open && down.ask == *ask) {
            return Some(Kind::Lower);
        }
        let round = self.round.as_ref()?;
        let before = round.gave.get(&from)?.open?;
        (*ask == self.notes_ask(round.after, before)).then_some(Kind::Notes)
    }

    /// WHAT AN ASK THAT IS OVER CAME TO (every peer it went to answered,
    /// or left). A gap that it asked and that is as it was: passed over.
    /// An id that it asked for and the value still does not know: asked
    /// for in vain (of the ask for what lies below the floor too,
    /// wherever the floor is now).
    fn settle(&mut self, now_ms: u64) {
        let over = |open: &Open| open.over().then(|| open.ask.clone());
        let gap = self.asking.gap.as_ref().and_then(over);
        let below = self.asking.below.as_ref().and_then(|below| over(&below.open));
        if let Some(range) = gap.as_ref().and_then(|ask| ask.range) {
            if self.gaps(now_ms).contains(&range) {
                self.asking.passed.insert((range.before, range.after));
            }
        }
        let wanted = gap.iter().chain(&below).flat_map(|ask| &ask.wanted);
        let failed: Vec<Id> = wanted.filter(|id| !self.known(id)).copied().collect();
        self.asking.failed.extend(failed);
    }

    /// What to ask of the `peers` peers there are, at `now_ms`, for at
    /// most `most` lines: the caller sends it to each of them, and hands
    /// it back with each answer ([`HeldRoom::take_answer`]). None: there
    /// is nothing new to ask now (what was asked and is still open is
    /// not said again), or nobody to send it to. WHOM IT GOES TO:
    /// [`HeldRoom::goes_to`]. See the module.
    pub fn ask(&mut self, peers: u32, now_ms: u64, most: u32) -> Option<RoomAsk> {
        // (An ask that nobody is sent, since every peer it is for is
        // followed down by itself or was, is not said; where it is over
        // as it is made, what is due after it is said at once.)
        for _ in 0..2 {
            let ask = self.due(peers, now_ms, most)?;
            if self.goes_to(&ask) != 0 {
                return Some(ask);
            }
            self.settle(now_ms);
        }
        None
    }

    /// The ask that is due, made and remembered: [`HeldRoom::ask`].
    fn due(&mut self, peers: u32, now_ms: u64, most: u32) -> Option<RoomAsk> {
        // (A peer that is shut is none of the peers there are to ask.)
        let to = self.open_to(peers);
        if to == 0 || most == 0 {
            return None;
        }
        // (What is remembered of gaps that are gaps no more, and of ids
        // that nothing names now, is let go.)
        let gaps = self.gaps(now_ms);
        let missing: BTreeSet<Id> = self.missing(now_ms).into_iter().collect();
        let pinned = self.pinned.message.filter(|id| !self.known(id));
        let is_gap = |(before, after): &(RoomKey, Option<RoomKey>)| {
            gaps.contains(&RoomRange {
                after: *after,
                before: *before,
            })
        };
        self.asking.passed.retain(is_gap);
        self.asking
            .failed
            .retain(|id| missing.contains(id) || pinned == Some(*id));
        // THE RANGE: the newest gap that was not passed over; with none,
        // below the floor, unless that was asked of this floor.
        let passed = &self.asking.passed;
        let unpassed = |gap: &&RoomRange| !passed.contains(&(gap.before, gap.after));
        let gap = gaps.iter().rev().find(unpassed).copied();
        let request = self.request().map(|below| &below.open);
        let below = gap.is_none() && self.edge.is_none() && request.is_none();
        // The ask for a gap or by ids that is open is waited for, while
        // the gap it asked is a gap: until then no other is made. And so
        // the request, while it stands.
        fn waits<'a>(open: Option<&'a Open>, gaps: &[RoomRange]) -> Option<&'a Open> {
            let gone = |range: RoomRange| range.after.is_some() && !gaps.contains(&range);
            open.filter(|open| !open.over() && !open.ask.range.is_some_and(gone))
        }
        let gap_waits = waits(self.asking.gap.as_ref(), &gaps);
        let below_waits = waits(request, &gaps);
        if !below && gap_waits.is_some() {
            return None;
        }
        let range = gap.or(below.then(|| RoomRange {
            after: None,
            before: self.floor.unwrap_or(RoomKey::LAST),
        }));
        // THE WANTED: the pinned message; and what the lines name, the
        // newest line's first. Not what was asked for in vain, and not
        // what an ask that is waited for asks.
        let asked = |id: &Id| {
            let open = |open: Option<&Open>| open.is_some_and(|open| open.ask.wanted.contains(id));
            self.asking.failed.contains(id) || open(gap_waits) || open(below_waits)
        };
        let mut wanted: Vec<Id> = pinned.filter(|id| !asked(id)).into_iter().collect();
        let lines: Vec<_> = self.in_order(now_ms).collect();
        for (_, line, names) in lines.into_iter().rev() {
            let Some(line) = line.filter(|_| names) else {
                continue;
            };
            for id in line.line.parents.iter().filter(|id| !self.known(id)) {
                if wanted.len() < MAX_ROOM_WANTED && !wanted.contains(id) && !asked(id) {
                    wanted.push(*id);
                }
            }
        }
        // THE REQUEST IS NOT SENT TO A PEER THAT WAS FOLLOWED DOWN BY
        // ITSELF SINCE IT CAME: its own asks are for all it holds below
        // the floor its asking began under, and the floor only comes
        // down. While they go on, it is counted for the request when
        // they end; after, at once. And a request that is not sent to
        // every peer asks for nothing by id: what the lines name is
        // asked of them all, by the ask that is due after it.
        let apart = |from: &&u32| below && to & bit(**from) != 0;
        let apart: Vec<u32> = self.down.keys().filter(apart).copied().collect();
        if !apart.is_empty() {
            wanted.clear();
        }
        if range.is_none() && wanted.is_empty() {
            return None;
        }
        let ask = RoomAsk {
            room: self.name.clone(),
            wanted,
            range,
            most,
        };
        let open = Open::of(&ask, to);
        let sent = if below {
            let mut request = Below {
                open,
                at_ms: now_ms,
                gave: 0,
                unchecked: 0,
                walks: 0,
            };
            for from in apart {
                match self.down.get(&from) {
                    Some(down) if !down.open => request.ended(from, down.wall),
                    _ => request.walks |= bit(from),
                }
            }
            let sent = request.sent();
            self.asking.below = Some(request);
            sent
        } else {
            self.asking.gap = Some(open);
            to
        };
        // It is counted for each peer it is sent to.
        for from in (0..ROOM_ASK_PEERS).filter(|from| sent & bit(*from) != 0) {
            self.spend(from, now_ms, 1);
        }
        Some(ask)
    }

    // ------------------------------------------- the asks made of a peer

    /// Whether peer `from` is SHUT: as many asks were made of it in its
    /// window as are made of one peer, or it said that it answers no
    /// more ([`HeldRoom::refused`]). It is asked nothing, by no door,
    /// until its window has passed and it is asked as one that came
    /// ([`HeldRoom::again`], or its own coming).
    fn shut(&self, from: u32) -> bool {
        self.asked.get(&from).is_some_and(|asked| asked.count >= PEER_ASKS)
    }

    /// The peers numbered under `peers` that may be asked, a bit each:
    /// not one that is shut.
    fn open_to(&self, peers: u32) -> u64 {
        let open = (0..peers.min(ROOM_ASK_PEERS)).filter(|from| !self.shut(*from));
        open.fold(0, |to, from| to | bit(from))
    }

    /// `asks` asks are made of peer `from` at `now_ms`: counted in the
    /// window that is open for it.
    fn spend(&mut self, from: u32, now_ms: u64, asks: u32) {
        let was = Counted::at(self.asked.get(&from).copied(), now_ms);
        let count = was.count.saturating_add(asks).min(PEER_ASKS);
        self.asked.insert(from, Counted { count, ..was });
    }

    /// PEER `from` SAID THAT IT ANSWERS NO MORE FOR NOW
    /// (`crate::wire::RoomRefused`: its word for [`Refused::Enough`]).
    /// It will answer nothing: no ask waits for it, as of a peer that
    /// left ([`HeldRoom::peer_left`]). AND IT IS SHUT: this device asks
    /// it nothing more until one window of ITS OWN clock has passed from
    /// `now_ms`, whatever is due and though the peer comes again; then
    /// it is asked as one that came ([`HeldRoom::again`]). The other
    /// peers are asked as before. (The word is that peer's, about its
    /// own answers: said falsely, it keeps that peer's answers from
    /// this device, and nothing else.)
    pub fn refused(&mut self, from: u32, now_ms: u64) -> Writes {
        if from < ROOM_ASK_PEERS {
            let spent = Counted {
                began_ms: now_ms,
                count: PEER_ASKS,
            };
            self.asked.insert(from, spent);
        }
        self.peer_left(from, now_ms)
    }

    /// THE PEERS THAT ARE ASKED AGAIN. A peer that is shut is asked
    /// nothing until one window of this device's clock has passed since
    /// its window began, or since it said that it answers no more.
    /// NOTHING HERE GOES BY A TIMER: the caller calls this where it asks
    /// what is due ([`HeldRoom::ask`]), and each peer numbered under
    /// `peers` whose window has passed by `now_ms` is then asked AS ONE
    /// THAT CAME ([`HeldRoom::peer_came`]): what to ask each, with the
    /// peer's number. (A clock that went back shuts no peer for longer
    /// than a window from the time it shows now.) WHETHER SUCH A PEER IS
    /// LINKED NOW IS NOT KNOWN HERE: for one that is gone the caller
    /// answers with [`HeldRoom::peer_left`]. See the module.
    pub fn again(&mut self, peers: u32, now_ms: u64, most: u32) -> Vec<(u32, RoomAsk)> {
        for asked in self.asked.values_mut() {
            asked.began_ms = asked.began_ms.min(now_ms);
        }
        // (Whether a window has passed is looked at in ONE place: a
        // peer that is shut and comes inside its window is asked
        // nothing and stays as it is, `peer_came`.)
        let shut = |(from, asked): (&u32, &Counted)| {
            (asked.count >= PEER_ASKS && *from < peers).then_some(*from)
        };
        let back: Vec<u32> = self.asked.iter().filter_map(shut).collect();
        let mut asks = vec![];
        for from in back {
            let its = self.peer_came(from, now_ms, most);
            asks.extend(its.into_iter().map(|ask| (from, ask)));
        }
        asks
    }

    /// THE PEERS AN ASK GOES TO that [`HeldRoom::ask`] said: those it is
    /// sent to and whose answer to it is waited for, a bit a peer's
    /// number.
    pub fn goes_to(&self, ask: &RoomAsk) -> u64 {
        let below = self.asking.below.as_ref().filter(|below| below.open.ask == *ask);
        let gap = self.asking.gap.as_ref().filter(|open| open.ask == *ask);
        below.map_or(0, Below::sent) | gap.map_or(0, Open::waited)
    }

    /// A PEER CAME, and the caller numbers it `from`: WHAT TO ASK THAT
    /// PEER, and it alone. Its coming changes only what the value holds
    /// about that peer: lines are taken of it again, as many as the
    /// value keeps; an ask of its own that was open is open no longer;
    /// where it was asked down to is forgotten, and it is followed down
    /// again. THE COUNTS OF A WINDOW ARE NOT GIVEN BACK FOR IT: neither
    /// the answers this device gave that peer ([`HeldRoom::answer_to`])
    /// nor the asks it made of it. A peer that is shut, or has fewer
    /// asks left in its window than a coming takes, is asked NOTHING
    /// and nothing of this changes: it is shut until its window has
    /// passed ([`HeldRoom::again`]). NO ASK TO ANOTHER
    /// PEER IS MADE, MADE AGAIN OR FORGOTTEN FOR IT: what the others
    /// were asked stands, the round of asking for notes goes on with
    /// them, and what they were asked in vain is not asked of them
    /// again. The asks, in this order (the caller sends each to that
    /// peer, and hands it back with its answer,
    /// [`HeldRoom::take_answer`]): for the notes made since the ceiling
    /// the device came back with, by which it enters the round; for the
    /// lines written since, at most `most` an answer; the ask for a gap
    /// that is waited for and the request for what lies below the floor
    /// that stands, each as it was made, which now wait for its answer
    /// too; and one of its own for WHAT THE PEERS BEFORE IT WERE ASKED
    /// IN VAIN: the ids that no peer brought, and the newest gap that
    /// every peer left as it was. What nobody was asked yet is not
    /// among them: [`HeldRoom::ask`] says it, for every peer. See the
    /// module.
    pub fn peer_came(&mut self, from: u32, now_ms: u64, most: u32) -> Vec<RoomAsk> {
        if from >= ROOM_ASK_PEERS {
            return vec![];
        }
        let asked = Counted::at(self.asked.get(&from).copied(), now_ms);
        if asked.count + COMING_ASKS > PEER_ASKS {
            let spent = Counted {
                count: PEER_ASKS,
                ..asked
            };
            self.asked.insert(from, spent);
            return vec![];
        }
        // (A window that has passed is over: a new one begins with what
        // is asked now.)
        self.asked.insert(from, asked);
        self.taken.remove(&from);
        self.down.remove(&from);
        self.asking.since.remove(&from);
        self.asking.came.remove(&from);
        self.first.retain(|(peer, _), _| *peer != from);
        let mut asks = vec![self.notes_of(from)];
        asks.extend(self.newer_of(from, most));
        asks.extend(self.missing_of(from, now_ms, most));
        self.spend(from, now_ms, asks.len() as u32);
        asks
    }

    /// What a peer that came is asked for what is missing: the asks
    /// that are open and take it in, and its own for what the peers
    /// before it were asked in vain ([`HeldRoom::peer_came`]).
    fn missing_of(&mut self, from: u32, now_ms: u64, most: u32) -> Vec<RoomAsk> {
        if most == 0 {
            return vec![];
        }
        let gaps = self.gaps(now_ms);
        let mut asks = vec![];
        // The ask for a gap that is waited for (while its gap is a gap).
        let gone = |range: RoomRange| range.after.is_some() && !gaps.contains(&range);
        let waited = |open: &&mut Open| !open.over() && !open.ask.range.is_some_and(gone);
        let mut ranged = false;
        if let Some(open) = self.asking.gap.as_mut().filter(waited) {
            open.joined(from);
            ranged = open.ask.range.is_some();
            asks.push(open.ask.clone());
        }
        // (What those two ask for by id is not asked of it once more.)
        let mut asked: Vec<Id> = asks.iter().flat_map(|ask| ask.wanted.clone()).collect();
        // The request that stands.
        let floor = self.floor.unwrap_or(RoomKey::LAST);
        let stands = |below: &&mut Below| below.open.ask.range.is_some_and(|range| range.before == floor);
        if let Some(below) = self.asking.below.as_mut().filter(stands) {
            below.open.joined(from);
            below.gave &= !bit(from);
            below.unchecked &= !bit(from);
            below.walks &= !bit(from);
            below.at_ms = now_ms;
            asked.extend(&below.open.ask.wanted);
            asks.push(below.open.ask.clone());
        }
        // Its own: the ids that were asked for in vain and are still
        // not known, the newest lines' first; and the newest gap that
        // was passed over, unless it was taken into an ask for a gap.
        let passed = &self.asking.passed;
        let was_passed = |gap: &&RoomRange| passed.contains(&(gap.before, gap.after));
        let range = gaps.iter().rev().find(was_passed).copied().filter(|_| !ranged);
        let failed = |id: &Id| {
            self.asking.failed.contains(id) && !self.known(id) && !asked.contains(id)
        };
        let pinned = self.pinned.message.filter(failed);
        let mut wanted: Vec<Id> = pinned.into_iter().collect();
        let lines: Vec<_> = self.in_order(now_ms).collect();
        for (_, line, names) in lines.into_iter().rev() {
            let Some(line) = line.filter(|_| names) else {
                continue;
            };
            for id in line.line.parents.iter().filter(|id| failed(id)) {
                if wanted.len() < MAX_ROOM_WANTED && !wanted.contains(id) {
                    wanted.push(*id);
                }
            }
        }
        if range.is_some() || !wanted.is_empty() {
            let ask = RoomAsk {
                room: self.name.clone(),
                wanted,
                range,
                most,
            };
            self.asking.came.insert(from, ask.clone());
            asks.push(ask);
        }
        asks
    }

    /// FOR THE CHECKS ALONE: the value is to have made this ask of `peers`
    /// peers, whatever it holds.
    #[cfg(test)]
    pub fn ask_as(&mut self, ask: &RoomAsk, peers: u32, now_ms: u64) {
        let open = Open::of(ask, bits(peers));
        match ask.range {
            Some(RoomRange {
                after: Some(after),
                before,
            }) if ask.most == 0 => {
                let asked = Gave {
                    open: Some(before),
                    pages: 0,
                    newest: None,
                    done: false,
                };
                let peers = 0..peers.min(ROOM_ASK_PEERS);
                self.round = Some(Round {
                    after,
                    gave: peers.map(|from| (from, asked)).collect(),
                });
            }
            Some(RoomRange { after: None, .. }) => {
                self.asking.below = Some(Below {
                    open,
                    at_ms: now_ms,
                    gave: 0,
                    unchecked: 0,
                    walks: 0,
                });
            }
            _ => self.asking.gap = Some(open),
        }
    }

    /// PEER `from` WILL ANSWER NOTHING: it left, or the caller's request
    /// to it came to nothing. No ask waits for it, and no answer of its
    /// to an ask made before is taken. An ask that it alone had not
    /// answered is over, with all that follows ([`HeldRoom::ask`] says
    /// what to ask then); and so a round of asking for notes that waited
    /// for it alone, which may write the ceiling.
    pub fn peer_left(&mut self, from: u32, now_ms: u64) -> Writes {
        let head = self.head();
        if from >= ROOM_ASK_PEERS {
            return Writes::default();
        }
        if let Some(below) = self.asking.below.as_mut() {
            below.ended(from, false);
        }
        if let Some(open) = self.asking.gap.as_mut() {
            open.answered(from);
        }
        self.asking.since.remove(&from);
        self.asking.came.remove(&from);
        self.down.remove(&from);
        self.first.retain(|(peer, _), _| *peer != from);
        if let Some(gave) = self.round.as_mut().and_then(|round| round.gave.get_mut(&from)) {
            gave.open = None;
        }
        self.settle(now_ms);
        self.round_over();
        self.close(head, Writes::default())
    }

    /// Whether peer `from` gave, since it came, as many lines as the value
    /// keeps, or has no number that is asked: no line of an answer of
    /// its is taken until it comes again, and it need not be asked.
    pub fn spent(&self, from: u32) -> bool {
        from >= ROOM_ASK_PEERS || self.taken.get(&from).is_some_and(|gave| *gave >= self.keep)
    }

    // ---------------------------------------------- the lines written since

    /// WHAT WAS WRITTEN WHILE THIS DEVICE WAS AWAY, or before peer
    /// `from` came: what to ask that peer for the lines that stand above
    /// the value's newest slot, at most `most` of them. Its own ask,
    /// made when it comes ([`HeldRoom::peer_came`]). None: no line is
    /// asked for (`most` 0); or the value has no slot, and
    /// [`HeldRoom::ask`] asks for everything. What an answer leaves
    /// missing below its lowest line, [`HeldRoom::ask`] asks. It is
    /// handed no time. See the module.
    fn newer_of(&mut self, from: u32, most: u32) -> Option<RoomAsk> {
        if most == 0 {
            return None;
        }
        let newest = *self.slots.keys().next_back()?;
        let ask = RoomAsk {
            room: self.name.clone(),
            wanted: vec![],
            range: Some(RoomRange {
                after: Some(newest),
                before: RoomKey::LAST,
            }),
            most,
        };
        self.asking.since.insert(from, ask.clone());
        Some(ask)
    }

    /// FOR THE CHECKS ALONE: each of the peers numbered under `peers` is
    /// asked for the lines written since, as one that came is
    /// ([`HeldRoom::peer_came`]): the one ask that goes to each of them.
    /// None: such an ask is open, or there is nobody to ask, or nothing
    /// to ask for.
    #[cfg(test)]
    pub fn ask_newer(&mut self, peers: u32, most: u32) -> Option<RoomAsk> {
        if !self.asking.since.is_empty() {
            return None;
        }
        let peers = 0..peers.min(ROOM_ASK_PEERS);
        peers.filter_map(|from| self.newer_of(from, most)).last()
    }

    // ------------------------------------------------ the notes made since

    /// The ask for the notes alone that stand from `after` up to the
    /// place `before`.
    fn notes_ask(&self, after: RoomKey, before: RoomKey) -> RoomAsk {
        RoomAsk {
            room: self.name.clone(),
            wanted: vec![],
            range: Some(RoomRange {
                after: Some(after),
                before,
            }),
            most: 0,
        }
    }

    /// PEER `from` ENTERS THE ROUND: what to ask it for the notes made
    /// since the ceiling this device came back with. Its own ask, made
    /// when it comes ([`HeldRoom::peer_came`]); what it gave in the
    /// round before, if it was in it, counts no more. The round goes on
    /// with the other peers as it was. What an answer's
    /// [`AnswerTook::more`] says goes to the peer that gave that
    /// answer. It is handed no time: nothing here goes by a clock. See
    /// the module.
    fn notes_of(&mut self, from: u32) -> RoomAsk {
        let after = RoomKey {
            at_ms: self.came_with.unwrap_or(0),
            ..FIRST
        };
        // The first ask is open for the peer it goes to.
        let asked = Gave {
            open: Some(RoomKey::LAST),
            pages: 0,
            newest: None,
            done: false,
        };
        let round = self.round.get_or_insert_with(|| Round {
            after,
            gave: BTreeMap::new(),
        });
        round.gave.insert(from, asked);
        let after = round.after;
        self.notes_ask(after, RoomKey::LAST)
    }

    /// FOR THE CHECKS ALONE: each of the peers numbered under `peers`
    /// enters the round, as one that came does
    /// ([`HeldRoom::peer_came`]): the one ask that goes to each of them.
    /// None: the round was begun, or there is nobody to ask.
    #[cfg(test)]
    pub fn ask_notes(&mut self, peers: u32) -> Option<RoomAsk> {
        if self.round.is_some() {
            return None;
        }
        let peers = 0..peers.min(ROOM_ASK_PEERS);
        peers.map(|from| self.notes_of(from)).last()
    }

    /// An answer to the ask of the round that was open for peer `from`
    /// was taken at `now_ms`, and nothing of it is by a writer the caller
    /// does not know: what it is to the round. `took`: what became of its
    /// notes. It is counted for that peer; if the round ends with it,
    /// the ceiling is written; and what is answered here is the next ask
    /// for that peer, if it may hold more.
    fn round_took(
        &mut self,
        ask: &RoomAsk,
        answer: &RoomAnswer,
        from: u32,
        took: &[Outcome],
        now_ms: u64,
    ) -> Option<RoomAsk> {
        let range = ask.range?;
        let shut = self.shut(from);
        // Of the notes it gave that stand inside what was asked: the
        // lowest place, and the time of the newest that is believed. (No
        // other note was judged, and no other counts for anything.)
        let mut lowest: Option<RoomKey> = None;
        let mut newest: Option<u64> = None;
        for (note, what) in answer.notes.iter().zip(took) {
            let Some(at) = note_place(note).filter(|at| range.noted(at)) else {
                continue;
            };
            lowest = Some(lowest.map_or(at, |lowest| lowest.min(at)));
            // (A note dated later than this device's time counts as
            // dated now: above that, a note still on its way as it is
            // written would be passed by.)
            if believed(what) {
                newest = newest.max(Some(at.at_ms.min(now_ms)));
            }
        }
        let round = self.round.as_mut()?;
        let after = round.after;
        let gave = round.gave.get_mut(&from)?;
        gave.pages += 1;
        gave.newest = gave.newest.max(newest);
        // A FULL ANSWER: the peer is asked on under the lowest note it
        // gave that was asked for (which stands under where this ask
        // ended), unless it was asked as often as a round asks one peer,
        // or as often as one peer is asked in a window.
        let full = answer.notes.len() >= MAX_ANSWER_NOTES;
        let on = full && gave.pages < ROOM_NOTE_PAGES && !shut;
        gave.open = lowest.filter(|_| on);
        gave.done = !full;
        let open = gave.open;
        if let Some(lowest) = open {
            self.spend(from, now_ms, 1);
            return Some(self.notes_ask(after, lowest));
        }
        self.round_over();
        None
    }

    /// THE ROUND IS OVER when no ask of it is open: every peer it asked
    /// is done, was asked as often as a round asks one peer, or left.
    /// Then, and only then, THE CEILING IS WRITTEN: the lowest of what
    /// the peers brought that were done in a round that ended since the
    /// value was made or made again, less the judge's window; and never
    /// under the ceiling the device came back with. (A note that had not
    /// reached a peer when it answered is dated, by an honest clock, no
    /// earlier than this device's time less the window.) A peer that
    /// brought nothing counts for nothing here. So the ceiling can stand
    /// lower after a round than a round before it put it: one peer's
    /// word is taken back when another brings less.
    fn round_over(&mut self) {
        let Some(round) = self.round.as_ref() else {
            return;
        };
        if round.gave.values().any(|gave| gave.open.is_some()) {
            return;
        }
        let done = round.gave.values().filter(|gave| gave.done);
        let Some(lowest) = done.filter_map(|gave| gave.newest).min() else {
            return;
        };
        let lowest = self.brought.map_or(lowest, |was| was.min(lowest));
        self.brought = Some(lowest);
        let to = lowest.saturating_sub(ROOM_LIVE_WINDOW_MS);
        self.ceiling = Some(to).max(self.came_with);
    }

    // ------------------------------------------------------- answering

    /// THE ANSWER TO AN ASK OF PEER `from`, COUNTED: `from` is the
    /// caller's number for the peer that asks. IN ONE WINDOW OF THIS
    /// DEVICE'S CLOCK (`now_ms`; an hour, `ROOM_ANSWER_WINDOW_MS`) A PEER
    /// IS GIVEN NO MORE ANSWERS THAN GIVE IT TWICE ALL THAT THE VALUE
    /// KEEPS, AND NEVER FEWER THAN EIGHT COMINGS TAKE
    /// (`crate::wire::room_window_answers`); asking on, it is
    /// refused in one word, and so is a peer that has no number under
    /// `ROOM_ASK_PEERS`. The window begins with the first answer counted
    /// in it, and an ask at or after its end begins a new one. A PEER'S
    /// COMING GIVES NOTHING BACK. An ask for another room is refused in
    /// another word and counts for nothing. What an answer holds:
    /// [`HeldRoom::answer`]. See the module.
    pub fn answer_to(
        &mut self,
        from: u32,
        ask: &RoomAsk,
        peers: u32,
        now_ms: u64,
        wait_ms: u64,
    ) -> Result<RoomAnswer, Refused> {
        if ask.room != self.name {
            return Err(Refused::OtherRoom);
        }
        if from >= ROOM_ASK_PEERS {
            return Err(Refused::Enough);
        }
        let given = Counted::at(self.answered.get(&from).copied(), now_ms);
        if given.count >= room_window_answers(self.keep) {
            // (A clock that went back: the window stands as it begins now.)
            self.answered.insert(from, given);
            return Err(Refused::Enough);
        }
        let answer = self.answer(ask, peers, now_ms, wait_ms);
        let answer = answer.ok_or(Refused::OtherRoom)?;
        let count = given.count + 1;
        self.answered.insert(from, Counted { count, ..given });
        Ok(answer)
    }

    /// WHAT AN ANSWER TO AN ASK HOLDS, from what a page of this device
    /// reads at `now_ms`, counted for nobody: the door is
    /// [`HeldRoom::answer_to`]. None: the ask is for another room. `peers`
    /// and `wait_ms` as for [`HeldRoom::earlier`], which `start` goes by.
    /// See the module.
    pub(crate) fn answer(
        &self,
        ask: &RoomAsk,
        peers: u32,
        now_ms: u64,
        wait_ms: u64,
    ) -> Option<RoomAnswer> {
        if ask.room != self.name {
            return None;
        }
        let mut giving = Giving {
            answer: RoomAnswer {
                room: self.name.clone(),
                notes: vec![],
                lines: vec![],
                whole: true,
                start: false,
            },
            most: ask.most as usize,
            given: BTreeSet::new(),
            no_lines: false,
            no_notes: false,
            spare: false,
            no_wanted: false,
        };
        // A line as a page reads it: held, and not ended.
        let shown = |key: &RoomKey| match self.slots.get(key) {
            Some((_, Slot::Line(line, end))) if !end.is_some_and(|end| end <= now_ms) => Some(line),
            _ => None,
        };
        // To a first ask: the pin note and the pinned line.
        if ask.range == Some(RoomRange::ALL) {
            if let Some(note) = &self.pin {
                giving.note(self.pinned.note, note);
            }
            let pinned = self.pinned.message.and_then(|id| self.ids.get(&id));
            if let Some((key, line)) = pinned.and_then(|key| Some((key, shown(key)?))) {
                giving.line(key.id, line);
            }
        }
        // The wanted. They leave room for a line of the range, where the
        // ask has a range of lines.
        giving.spare = ask.range.is_some() && ask.most != 0;
        for id in &ask.wanted {
            let slot = self
                .ids
                .get(id)
                .and_then(|key| Some((key, &self.slots.get(key)?.1)));
            match slot {
                Some((key, Slot::Line(..))) => {
                    if let Some(line) = shown(key) {
                        giving.line(*id, line);
                    }
                }
                Some((_, Slot::Gone(note_id, note))) => giving.note(*note_id, note),
                Some((_, Slot::Ended)) => {}
                None => {
                    for (_, note_id, note) in self.marks_of(id) {
                        giving.note(*note_id, note);
                    }
                }
            }
        }
        giving.spare = false;
        if let Some(range) = ask.range {
            let notes_alone = ask.most == 0;
            // The range's lines, from its newest end. An ask for notes
            // alone asks for none.
            if !notes_alone {
                let above = |key: &RoomKey| !range.after.is_some_and(|after| *key <= after);
                let inside = self.slots.range(..range.before).rev();
                for (key, _) in inside.take_while(|(key, _)| above(key)) {
                    if let Some(line) = shown(key) {
                        giving.line(key.id, line);
                    }
                }
            }
            // The notes, by their kind: the pin note, the delete notes of
            // lines this device held, those of lines it never held, each
            // kind the newest first.
            let placed = |id: Id, note| (note_at(id, note), note);
            let pin = self.pin.as_ref();
            let pin = pin.map(|note| placed(self.pinned.note, note));
            let of_gone = self.slots.values().filter_map(|(_, slot)| match slot {
                Slot::Gone(id, note) => Some(placed(*id, note)),
                _ => None,
            });
            let mut gone: Vec<(RoomKey, &RoomNote)> = of_gone.collect();
            gone.sort_by_key(|(at, _)| Reverse(*at));
            let marks = self.marks.values().rev();
            let marks = marks.map(|(_, id, note)| placed(*id, note));
            let by_kind = pin.into_iter().chain(gone).chain(marks);
            if notes_alone {
                // Those inside the stretch by their places, in the one
                // order of those places: the newest first, whatever they
                // are. (An answer that is cut is followed from its last
                // note down, which is right in that order alone.)
                let inside = by_kind.filter(|(at, _)| range.noted(at));
                let mut notes: Vec<(RoomKey, &RoomNote)> = inside.collect();
                notes.sort_by_key(|(at, _)| Reverse(*at));
                for (at, note) in notes {
                    giving.note(at.id, note);
                }
            } else {
                // Those dated inside it.
                for (at, note) in by_kind {
                    if range.dated(at.at_ms) {
                        giving.note(at.id, note);
                    }
                }
            }
        }
        let mut answer = giving.answer;
        answer.start = answer.whole
            && ask.range.is_some_and(|range| range.after.is_none())
            && self.earlier(peers, now_ms, wait_ms) == Earlier::Start;
        Some(answer)
    }

    // ------------------------------------------------ an answer taken

    /// The answer of peer number `from` (of the peers the ask went to) to
    /// an ask this value made: the caller hands the ask back with it.
    /// ONLY AN ANSWER TO AN ASK THAT IS OPEN IS TAKEN, of a peer the ask
    /// went to, once: of any other, nothing ([`Why::NotAsked`]). AND ONE
    /// ANSWER AN ASK: while an answer waits for a writer the caller has
    /// not read ([`Reads::NotYet`]), that answer handed in again is
    /// taken, and of another answer of that peer to that ask nothing is
    /// judged.
    /// `writer`: what the caller read of an author IN THIS ROOM, by its
    /// account and key version, for a record's date, and of the block a
    /// line names as what its work starts from (the last number; 0 for a
    /// note): one of the four words of [`Reads`], and nothing else is
    /// taken for one. What became of it may say the next ask for that
    /// same peer ([`AnswerTook::more`]). See the module.
    pub fn take_answer(
        &mut self,
        ask: &RoomAsk,
        answer: &RoomAnswer,
        from: u32,
        now_ms: u64,
        writer: impl Fn(Account, u32, u64, u32) -> Reads,
    ) -> AnswerTook {
        let head = self.head();
        let mut writes = Writes::default();
        self.end_lines(now_ms, &mut writes);
        let open = self.opened(ask, from).filter(|_| answer.room == self.name);
        // ONE ANSWER AN ASK. While the first answer of this peer to this
        // ask waits for a writer the caller has not read, it is that
        // answer that is taken, handed in again: of any other, nothing
        // is judged. (Nor of what is no answer of the wire.)
        let taken = open.and_then(|kind| {
            let first = First::of(ask, answer)?;
            let waits = self.first.get(&(from, kind));
            let second = waits.is_some_and(|waits| waits.second(&first));
            (!second).then_some((kind, first))
        });
        let Some((kind, first)) = taken else {
            let left = |records: usize| vec![Outcome::Left(Why::NotAsked); records];
            return AnswerTook {
                notes: left(answer.notes.len()),
                lines: left(answer.lines.len()),
                writes: self.close(head, writes),
                more: None,
            };
        };
        let wanted = |id: &Id| ask.wanted.contains(id);
        let range = ask.range;
        // An ask for notes alone: its stretch is of the notes, by their
        // places, and no line is asked for by it.
        let notes_alone = kind == Kind::Notes;
        // This peer's own ask for what lies below the place it was asked
        // down to: nothing of it is in the floor's order. And whether it
        // is an ask for what lies below at all.
        let own = kind == Kind::Lower;
        let lower = range.filter(|_| matches!(kind, Kind::Below | Kind::Lower));
        // Whether its range begins at the floor or above it: what it gives
        // from its newest end then comes down to the floor in order.
        let down = |range: &RoomRange| !self.floor.is_some_and(|floor| range.before < floor);
        let from_floor = range.filter(down).filter(|_| !notes_alone && !own);
        let floor = self.floor;
        let mut unknown = false;
        let mut notes = vec![];
        for note in &answer.notes {
            let signed = &note.note;
            let named =
                matches!(&signed.what, RoomNoteWhat::Delete(RoomDelete { id, .. }) if wanted(id));
            let inside = |range: RoomRange| {
                if notes_alone {
                    note_place(note).is_some_and(|at| range.noted(&at))
                } else {
                    range.dated(signed.at_ms)
                }
            };
            let asked = named || range.is_some_and(inside);
            notes.push(if !asked {
                Outcome::Left(Why::NotAsked)
            } else {
                match writer(signed.author, signed.author_version, signed.at_ms, 0) {
                    Reads::Writer(by) => {
                        self.note_in(note, &by, Arrival::History, now_ms, &mut writes)
                    }
                    Reads::NotYet => {
                        unknown = true;
                        Outcome::Left(Why::UnknownWriter)
                    }
                    Reads::BeyondReach => Outcome::Left(Why::Unchecked),
                    Reads::NoKey => Outcome::Left(Why::NoKey),
                }
            });
        }
        let mut lines = vec![];
        for line in &answer.lines {
            let signed = &line.line;
            let stretch = range.filter(|_| !notes_alone);
            let asked = room_line_id(signed).is_ok_and(|id| {
                wanted(&id) || stretch.is_some_and(|range| range.holds(&RoomKey::of(signed, id)))
            });
            lines.push(if !asked {
                Outcome::Left(Why::NotAsked)
            } else {
                let block = signed.work.block;
                match writer(signed.author, signed.author_version, signed.at_ms, block) {
                    Reads::Writer(by) => {
                        let history = Arrival::History;
                        self.line_in(line, &by, history, Some(from), now_ms, &mut writes)
                    }
                    Reads::NotYet => {
                        unknown = true;
                        Outcome::Left(Why::UnknownWriter)
                    }
                    Reads::BeyondReach => Outcome::Left(Why::Unchecked),
                    Reads::NoKey => Outcome::Left(Why::NoKey),
                }
            });
        }
        // (Which answer waits, while one does.)
        match unknown {
            true => self.first.insert((from, kind), first),
            false => self.first.remove(&(from, kind)),
        };
        // IN THEIR TURN: the lines inside such a range that were not asked
        // for by their ids, and of a first answer not the one its pin note
        // names. The floor comes down to the lowest of them that is held.
        // A line outside the range was not asked for and brings no floor
        // down, though the value holds it: one that stands apart, given
        // for a gap's ask, would else be read as filled in order.
        let in_turn = |range: RoomRange| {
            let first = range == RoomRange::ALL;
            let pinned = |id: &Id| {
                let names = |note: &RoomNote| note.note.what == RoomNoteWhat::Pin(Some(*id));
                first && answer.notes.iter().any(names)
            };
            let placed = answer.lines.iter().enumerate().filter_map(|(n, line)| {
                let id = room_line_id(&line.line).ok()?;
                Some((RoomKey::of(&line.line, id), n))
            });
            let its_turn = move |(key, _): &(RoomKey, usize)| {
                range.holds(key) && !wanted(&key.id) && !pinned(&key.id)
            };
            placed.filter(its_turn).collect::<Vec<(RoomKey, usize)>>()
        };
        if let Some(range) = from_floor.filter(|_| !unknown) {
            for (key, _) in in_turn(range) {
                if self.ids.get(&key.id) == Some(&key) {
                    self.reached(key);
                }
            }
        }
        // THE LOWEST LINE that an answer to an ask for what lies below
        // gave in its turn; and whether it COULD NOT BE CHECKED. It is
        // dated before the chain's log of the room reaches, then, by the
        // caller's own reading: so is everything under it, whoever gives
        // it, and nothing under it is asked of this peer.
        let lowest = lower
            .filter(|_| !unknown)
            .and_then(|range| in_turn(range).into_iter().min());
        let wall = lowest.is_some_and(|(_, n)| lines[n] == Outcome::Left(Why::Unchecked));
        let lowest = lowest.map(|(key, _)| key);
        let held = |key: &RoomKey| self.ids.get(&key.id) == Some(key);
        // ASKED DOWN TO: the lowest line that an answer to an ask for what
        // lies below gave in its turn is not held (the floor did not reach
        // it), or the ask was this peer's own. What lies below that line
        // is asked of this peer, and of no other. (Never from a place it
        // was asked down to already: its own asks go down, and while they
        // do and after it is sent no request.) Not under a line that
        // could not be checked. And not of a peer that is shut: what
        // the judge drops is counted against nobody, so a peer could
        // else lead the asking down for ever, a line at a time; it
        // leads it as far as the asks of one window go.
        let mut lower_ask = None;
        if lower.is_some() && !unknown {
            let on = lowest.filter(|lowest| {
                let open = self.edge.is_none() && !self.spent(from) && !self.shut(from);
                (own || !held(lowest)) && !wall && open
            });
            match on {
                Some(under) => {
                    let next = RoomAsk {
                        room: self.name.clone(),
                        wanted: vec![],
                        range: Some(RoomRange {
                            after: None,
                            before: under,
                        }),
                        most: ask.most,
                    };
                    let down = Down {
                        ask: next.clone(),
                        open: true,
                        wall: false,
                    };
                    self.down.insert(from, down);
                    self.spend(from, now_ms, 1);
                    lower_ask = Some(next);
                }
                // (This peer's own ask brought nothing to ask on from: it
                // is asked no further down, and is counted for the
                // request that waited for it.)
                None if own => {
                    if let Some(down) = self.down.get_mut(&from) {
                        down.open = false;
                        down.wall = wall;
                    }
                    if let Some(below) = self.asking.below.as_mut() {
                        below.ended(from, wall);
                    }
                }
                None => {}
            }
        }
        // COUNTED, once the caller knows of every writer in it: its peer
        // has answered this ask. For the request: as one that brought the
        // floor down; or as one that is followed down by itself from
        // here, which is counted when that ends; or as one that gave only
        // what could not be checked, or nothing below (whatever else it
        // brought, and whatever it says of where the room starts:
        // `Earlier::None`).
        if !unknown {
            match kind {
                Kind::Below => {
                    let came_down = self.floor != floor;
                    if let Some(below) = self.asking.below.as_mut() {
                        if came_down {
                            below.open.answered(from);
                            below.gave |= bit(from);
                        } else if lower_ask.is_some() {
                            below.walks |= bit(from);
                        } else {
                            below.ended(from, wall);
                        }
                    }
                }
                Kind::Gap => {
                    if let Some(open) = self.asking.gap.as_mut() {
                        open.answered(from);
                    }
                }
                // (A peer's own ask, made when it came: it is over.)
                Kind::Since => {
                    self.asking.since.remove(&from);
                }
                Kind::Came => {
                    self.asking.came.remove(&from);
                }
                Kind::Lower | Kind::Notes => {}
            }
        }
        let mut more = lower_ask;
        if !unknown {
            // What an ask that is over came to: a gap passed over, ids
            // asked for in vain.
            self.settle(now_ms);
            // The round of asking for notes.
            if notes_alone {
                more = self.round_took(ask, answer, from, &notes, now_ms);
            }
        }
        AnswerTook {
            notes,
            lines,
            writes: self.close(head, writes),
            more,
        }
    }
}

/// Whether a delete note is A MEMBER'S OWN: it shows its author to be the
/// author of the line it names (the id of the line that the note's
/// author signed as those 32 bytes is the id it names). Every other
/// delete that the judge accepted was made by a right.
fn own_delete(note: &RoomNote) -> bool {
    let RoomNoteWhat::Delete(RoomDelete {
        id,
        signed: Some(signed),
    }) = &note.note.what
    else {
        return false;
    };
    room_line_id_of(note.note.author, signed) == *id
}

/// A note's place among the notes: its time, and then the id handed in
/// (the note's own).
fn note_at(id: Id, note: &RoomNote) -> RoomKey {
    RoomKey {
        at_ms: note.note.at_ms,
        tick: note.note.tick,
        id,
    }
}

/// The same, with the id computed; none: it is no note.
fn note_place(note: &RoomNote) -> Option<RoomKey> {
    room_note_id(&note.note).ok().map(|id| note_at(id, note))
}

/// The Line slots that end, by their end.
trait Ends {
    fn extend_remove(&mut self, end: Option<u64>, key: &RoomKey);
}

impl Ends for BTreeSet<(u64, RoomKey)> {
    /// A Line slot is one no longer: it ends at no time.
    fn extend_remove(&mut self, end: Option<u64>, key: &RoomKey) {
        if let Some(end) = end {
            self.remove(&(end, *key));
        }
    }
}

/// An answer as it is filled, held to its bounds: each thing goes in
/// once, and only while the answer still packs with it.
struct Giving {
    answer: RoomAnswer,
    /// The most lines.
    most: usize,
    /// The ids of the lines and the notes that went in, or were tried.
    given: BTreeSet<Id>,
    /// A line did not go in: no line after it does. And so for the notes.
    no_lines: bool,
    no_notes: bool,
    /// WHAT GOES IN NOW LEAVES ROOM FOR A LINE OF THE RANGE (the wanted
    /// of an ask that has a range of lines): a line of the largest size
    /// still packs after it, and one line more is under the most lines.
    spare: bool,
    /// A wanted record did not go in for that: none after it does. (It
    /// is not counted as given: it may go in with the range, in its
    /// turn.)
    no_wanted: bool,
}

impl Giving {
    /// Whether the answer packs as it is; with `spare`, with room for a
    /// line of the largest size after it.
    fn packs(&self) -> bool {
        let room = if self.spare { MAX_LINE_IN_ANSWER } else { 0 };
        pack(&self.answer).is_ok_and(|bytes| bytes.len() + room <= MAX_ROOM_ANSWER)
    }

    /// A wanted record that leaves no room for the range stays out.
    fn spared(&mut self) {
        self.no_wanted = true;
        self.answer.whole = false;
    }

    fn line(&mut self, id: Id, line: &RoomLine) {
        if self.spare {
            if self.no_wanted || self.given.contains(&id) {
                return;
            }
            let most = self.most.min(MAX_ANSWER_LINES);
            self.answer.lines.push(line.clone());
            if self.answer.lines.len() < most && self.packs() {
                self.given.insert(id);
                return;
            }
            self.answer.lines.pop();
            return self.spared();
        }
        if self.no_lines || !self.given.insert(id) {
            return;
        }
        if self.answer.lines.len() < self.most {
            self.answer.lines.push(line.clone());
            if self.packs() {
                return;
            }
            self.answer.lines.pop();
        }
        self.no_lines = true;
        self.answer.whole = false;
    }

    fn note(&mut self, id: Id, note: &RoomNote) {
        if self.spare {
            if self.no_wanted || self.given.contains(&id) {
                return;
            }
            self.answer.notes.push(note.clone());
            if self.packs() {
                self.given.insert(id);
                return;
            }
            self.answer.notes.pop();
            return self.spared();
        }
        if self.no_notes || !self.given.insert(id) {
            return;
        }
        self.answer.notes.push(note.clone());
        if self.packs() {
            return;
        }
        self.answer.notes.pop();
        self.no_notes = true;
        self.answer.whole = false;
    }
}
