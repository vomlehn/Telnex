# TcsBridge: tcspecial's commander, inside an F´ deployment.
#
# To tcspecial the bridge is a ground station: it opens the configuration the
# vehicle flies, sends CONNECT and compares checksums, takes beacons, sends
# commands and data and receives data, all over the radio's UDP protocol,
# through tcsmoc-c's tcsmoc-c.h. To the rest of the deployment it is a
# component like any other: commands in, events and telemetry channels out.
#
# Which channels it has, and their IDs, are the configuration's: the model
# included at the end is written from it by
#     tcs-verify --fprime-model=fprime/Tcs/TcsBridge/model <configuration>
# and never by hand. See "F´: gateway_fprime" in docs/tcspecial-design.rst.

module Tcs {

  @ How many bytes of one datum a channel holds. A longer datum's first
  @ DATUM_BYTES go, with its whole length, and it is counted in DataCutShort
  constant DATUM_BYTES = 64

  @ The bytes of a datum, as many as a channel holds
  array DatumBytes = [DATUM_BYTES] U8

  @ One datum from a node drawn into the gateway node, as a channel holds it
  struct Datum {
    @ How many bytes the node produced, which may be more than are here
    length: U32
    @ Its first bytes, as many as there are or DATUM_BYTES
    bytes: DatumBytes
  }

  @ How long it has been since the vehicle's last beacon, counted in
  @ beacons missed in a row
  enum Stage : U8 {
    @ Nothing has arrived
    UNHEARD = 0
    @ Fewer than four missed
    HEARD = 1
    @ Four to seven missed
    AGING = 2
    @ Eight or more: waiting to be heard from again
    WAITING = 3
  }

  @ The bridge between an F´ deployment and tcspecial
  active component TcsBridge {

    # ------------------------------------------------------------------
    # Ports
    # ------------------------------------------------------------------

    @ The tick on which data is taken, channels are written and, while
    @ the bridge is not matched, a CONNECT is sent
    async input port schedIn: Svc.Sched drop

    @ Time get port
    time get port timeCaller

    import Fw.Command
    import Fw.Event
    import Fw.Channel

    # ------------------------------------------------------------------
    # Commands: one for each tcspecial command the bridge sends, and one
    # for data up to the gateway node
    # ------------------------------------------------------------------

    @ Ask whether tcspecial's command link answers
    async command PING opcode 0

    @ Start a node
    async command START_NODE(
      node: string size NODE_NAME_BYTES @< The node's name
    ) opcode 1

    @ Stop a node
    async command STOP_NODE(
      node: string size NODE_NAME_BYTES @< The node's name
    ) opcode 2

    @ Ask whether a node is running
    async command QUERY_NODE(
      node: string size NODE_NAME_BYTES @< The node's name
    ) opcode 3

    @ Arm a restart of the vehicle onto a configuration it holds, which
    @ the RESTART that follows must name with the same key
    async command RESTART_ARM(
      key: U64 @< The key, which the RESTART must carry
      $target: string size 64 @< The configuration's checksum, as tcs-verify prints it, or empty for this one's
    ) opcode 5

    @ Restart the vehicle onto the configuration the last RESTART_ARM
    @ named. Its beacons say whether it was taken; the bridge connects to
    @ the start that comes back by itself
    async command RESTART(
      key: U64 @< The key the last RESTART_ARM carried
      $target: string size 64 @< The checksum it carried, or empty for this configuration's
    ) opcode 6

    @ Ask how much memory the whole of tcspecial has, and how deep each
    @ of its threads has been into its stack: the memory goes to the
    @ Memory channels and a MemoryQueried event, and the thread that has
    @ used the most of its stack to a FullestThread event. One event, not
    @ one for each thread, so that a vehicle of many threads does not fill
    @ the deployment's event queue; a ground station that wants every
    @ thread asks tcspecial itself, as tcs-moc and memusage do
    async command QUERY_THREADS opcode 7

    @ Ask what a consolidator has sent, by trigger, and how often each of
    @ its inputs went into a datum held or as its default: the counts go to a
    @ ConsolidatorQueried event, and the input held most often -- the
    @ device likeliest to have gone quiet -- to a QuietestInput event. One
    @ event each, not one for each input, as QUERY_THREADS's are
    async command QUERY_CONSOLIDATOR(
      node: string size NODE_NAME_BYTES @< The consolidator's name
    ) opcode 8

    @ Ask what is wrong with what tcspecial runs beside its nodes, as a
    @ beacon's status flag, the AskStatus channel, says to: the error
    @ numbers of segsend, of the signals thread and of the nodes' threads
    @ go to the SegsendStatus, SignalsStatus and NodesStatus channels, and
    @ each to a StatusQueried event
    async command QUERY_STATUS opcode 9

    @ Send a datum up to the gateway node, which leaves it by its
    @ moc-out links for the nodes they reach: 1 or 0 to a heater, say.
    @ Sent only while the bridge is matched for commanding
    async command SEND_DATA(
      data: string size DATUM_BYTES @< The datum, as text
    ) opcode 4

    # ------------------------------------------------------------------
    # Events
    # ------------------------------------------------------------------

    @ The configuration could not be opened, so the bridge does nothing
    event OpenFailed(
      why: string size 256 @< What tcsmoc-c said
    ) severity warning high id 0 \
      format "The bridge does nothing: {}"

    @ The configuration opened is not the one the model was written from:
    @ write the model again with tcs-verify --fprime-model and rebuild, or
    @ open the configuration it was written from
    event ModelDiffers(
      opened: string size 64 @< The digest of the configuration opened
      model: string size 64 @< The digest the model was written from
    ) severity warning high id 1 \
      format "Opened sha256 {}, model sha256 {}: run tcs-verify --fprime-model"

    @ The base ID the deployment gave the bridge is not the gateway node's
    @ fprime_id_base: give the instance base id Tcs.TcsBridge.ID_BASE
    event BaseDiffers(
      given: U32 @< The instance's base ID
      model: U32 @< fprime_id_base
    ) severity warning high id 2 \
      format "Base ID {x} is not fprime_id_base {x}: use Tcs.TcsBridge.ID_BASE"

    @ The beacon watch failed, and is tried again
    event BeaconsFailed(
      why: string size 256 @< What tcsmoc-c said
    ) severity warning low id 3 \
      format "Beacons: {}" \
      throttle 10

    @ What the vehicle's beacons say has changed. A channel's text is
    @ shorter than a beacon's, so it is said here, each time it changes
    event BeaconSaid(
      said: string size 192 @< What the last beacon said
    ) severity activity high id 15 \
      format "The vehicle's beacon says: {}"

    @ A CONNECT was answered with this configuration's checksum
    event Matched severity activity high id 4 \
      format "Connected: tcspecial is flying this configuration"

    @ A CONNECT was answered with another configuration's checksum.
    @ Nothing but CONNECT goes until the two agree
    event ConfigurationDiffers(
      said: string size 192 @< What the vehicle's last beacon said
    ) severity warning high id 5 \
      format "tcspecial flies another configuration: its beacon says {}"

    @ A CONNECT could not be sent or was not answered
    event ConnectFailed(
      why: string size 256 @< What tcsmoc-c said
    ) severity warning low id 6 \
      format "CONNECT: {}" \
      throttle 10

    @ A PING was answered
    event PingAnswered severity activity high id 7 \
      format "PING answered"

    @ A command was not sent, or not answered
    event CommandFailed(
      cmd: string size 32 @< The command
      why: string size 256 @< What tcsmoc-c said
    ) severity warning low id 8 \
      format "{}: {}"

    @ A node command named a node the configuration does not have
    event NoSuchNode(
      cmd: string size 32 @< The command
      node: string size NODE_NAME_BYTES @< The name given
    ) severity warning low id 9 \
      format "{}: the configuration has no node called {}"

    @ tcspecial answered a node command
    event NodeAnswered(
      cmd: string size 32 @< The command
      node: string size NODE_NAME_BYTES @< The node
      status: string size 32 @< What tcspecial answered
    ) severity activity high id 10 \
      format "{} {}: {}"

    @ tcspecial said whether a node is running, and what became of its
    @ thread: NoThread where it could not be started, which is why a node
    @ nobody stopped is stopped
    event NodeQueried(
      node: string size NODE_NAME_BYTES @< The node
      running: bool @< Whether it is running
      thread: string size 32 @< Its thread's error number, by name
    ) severity activity high id 11 \
      format "{} is running: {}; its thread: {}"

    @ A datum was longer than a channel holds: its first DATUM_BYTES went,
    @ with its whole length
    event DatumCutShort(
      source: string size NODE_NAME_BYTES @< The node that produced it
      length: U32 @< How long it was
    ) severity warning low id 12 \
      format "{} sent {} bytes: a channel holds the first of them" \
      throttle 10

    @ A datum came from a source the model has no channel for, which a
    @ model written from this configuration never lacks: write the model
    @ again with tcs-verify --fprime-model and rebuild
    event NoChannel(
      source: string size NODE_NAME_BYTES @< The node that produced it
    ) severity warning high id 13 \
      format "{} sent a datum the model has no channel for: rewrite it" \
      throttle 10

    @ A node the configuration says sends values sent a datum that is not
    @ one: it went to no channel, and is counted in DataNotValues
    event NotAValue(
      source: string size NODE_NAME_BYTES @< The node that sent it
      why: string size 256 @< What tcsmoc-c said
    ) severity warning low id 16 \
      format "{} sent a datum that is not a value: {}" \
      throttle 10

    @ A node the configuration says sends decisions sent a datum that is
    @ not one: it went to no channel, and is counted in DataNotDecisions
    event NotADecision(
      source: string size NODE_NAME_BYTES @< The node that sent it
      why: string size 256 @< What tcsmoc-c said
    ) severity warning low id 19 \
      format "{} sent a datum that is not a decision: {}" \
      throttle 10

    @ A node the configuration says sends a whole number sent a datum that
    @ is not one of its type's width: it went to no channel, and is counted
    @ in DataNotWholes
    event NotAWhole(
      source: string size NODE_NAME_BYTES @< The node that sent it
      why: string size 256 @< What tcsmoc-c said
    ) severity warning low id 20 \
      format "{} sent a datum that is not a whole number of its type: {}" \
      throttle 10

    @ A node the configuration says sends a float sent a datum that is not
    @ one of its type's width: it went to no channel, and is counted in
    @ DataNotFloats
    event NotAFloat(
      source: string size NODE_NAME_BYTES @< The node that sent it
      why: string size 256 @< What tcsmoc-c said
    ) severity warning low id 26 \
      format "{} sent a datum that is not a float of its type: {}" \
      throttle 10

    @ A node the configuration says sends text sent a datum that is not
    @ UTF-8 within its type's most: it went to no channel, and is counted
    @ in DataNotStrings
    event NotAString(
      source: string size NODE_NAME_BYTES @< The node that sent it
      why: string size 256 @< What tcsmoc-c said
    ) severity warning low id 27 \
      format "{} sent a datum that is not text of its type: {}" \
      throttle 10

    @ A node the configuration says sends a structure sent a datum that is
    @ not its structure's width: it went to no channel, and is counted in
    @ DataNotStructures
    event NotAStructure(
      source: string size NODE_NAME_BYTES @< The node that sent it
      length: U32 @< How many bytes it sent
      width: U32 @< How many bytes its structure is
    ) severity warning low id 28 \
      format "{} sent {} bytes, and its structure is {}" \
      throttle 10

    @ tcspecial answered RESTART_ARM or RESTART
    event RestartAnswered(
      cmd: string size 32 @< The command
      status: string size 32 @< What tcspecial answered
    ) severity activity high id 18 \
      format "{}: {}"

    @ tcspecial said how much memory the whole of it has, in bytes
    event MemoryQueried(
      mapped: U64 @< Everything mapped, which a lock is held to the limit by
      resident: U64 @< What is in RAM
      locked: U64 @< What is locked into RAM
      lockLimit: U64 @< The limit on what may be locked, all ones for none
      threads: U32 @< How many threads it runs
    ) severity activity high id 21 \
      format "tcspecial has {} bytes mapped, {} resident, {} locked of a limit of {}, on {} threads"

    @ Of tcspecial's threads, the one that has used the most of its stack,
    @ as a share of what it was given: the one nearest to overflowing
    event FullestThread(
      role: string size 16 @< What the thread is for: main, node, commands and so on
      node: U32 @< The node it belongs to, all ones where it belongs to none
      deepest: U32 @< The most of its stack it has used, in bytes
      given: U32 @< The stack it was given, in bytes
    ) severity activity high id 22 \
      format "Fullest thread: {} of node {}, {} of {} stack bytes used"

    @ tcspecial said what a consolidator has sent since the vehicle started
    event ConsolidatorQueried(
      node: string size NODE_NAME_BYTES @< The consolidator
      sent: U64 @< The datums it has sent
      allNew: U64 @< Those sent with every input new
      interval: U64 @< Those sent as its interval came round
      moc: U64 @< Those sent for what came to its moc-in
      refused: U64 @< Readings refused for not being of their input's type
      inputs: U32 @< How many inputs it has
    ) severity activity high id 23 \
      format "{} has sent {} datums, {} all new, {} by interval, {} for the ground; {} readings refused; {} inputs"

    @ Of a consolidator's inputs, the one that went into a datum held the
    @ most often: the device likeliest to have gone quiet
    event QuietestInput(
      node: string size NODE_NAME_BYTES @< The consolidator
      position: U32 @< The input's position in its world-in, from nought
      timesHeld: U64 @< The datums it went into held
      timesNone: U64 @< Those it went into as its default
    ) severity activity high id 24 \
      format "{}'s input {} went into {} datums held and {} none"

    @ tcspecial said what is wrong with what it runs beside its nodes: of
    @ one part of its status, its error number, with its name and meaning
    @ as tcsmoc-c gives them. One event for each part
    event StatusQueried(
      part: string size 16 @< segsend, signals or nodes
      number: U16 @< Its error number, 0 where nothing is wrong
      name: string size 32 @< The number's name
      meaning: string size 64 @< What it means
    ) severity activity high id 25 \
      format "{} {} ({}): {}"

    @ A datum went up to the gateway node
    event DataSent(
      length: U32 @< How many bytes it was
    ) severity activity low id 17 \
      format "{} bytes sent up to the gateway node"

    @ Taking data failed
    event ReceiveFailed(
      why: string size 256 @< What tcsmoc-c said
    ) severity warning low id 14 \
      format "Data: {}" \
      throttle 10

    # ------------------------------------------------------------------
    # The model: constants and every channel, written from the
    # configuration
    # ------------------------------------------------------------------

    include "model/TcsBridgeModel.fppi"

  }

}
