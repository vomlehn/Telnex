// A ground station in C++, on tcsmoc-c.h.
//
// The same program as ground.c, written as C++ is: the header included as it
// stands, each handle held by a std::unique_ptr that closes it, and strings
// as std::string. It prints the same lines, which is what the test holds the
// two to.
//
// Arguments, all optional: --yaml or --xml, but not both, saying which of the
// example's two configuration files to read (YAML where neither is given);
// --restart, to arm a restart of the vehicle and restart it, which a station
// does only when it means to; --send=<text>, to send the text up to the
// gateway node, which leaves it by its moc-out links for the nodes they
// reach; the configuration; the gateway node to take data from and send to;
// and the node to ask about. Run from the repository's root none need
// be given, and it watches the ping example.
//
//     c++ ground.cpp -Iinclude target/debug/libtcsmoc_c.a
//         -lpthread -ldl -lm
//
// as one command.

#include <cstdint>
#include <cstdio>
#include <cstring>
#include <iostream>
#include <memory>
#include <string>
#include <vector>

#include "tcsmoc-c.h"

namespace {

// The example's configuration, without its extension.
const std::string STEM = "examples/ping/ping";

// The key a restart is armed with, which the restart must carry.
const std::uint64_t ARM_KEY = 0x1234;

/** Says whether the station is matched with the vehicle, for listening and
 * for commanding.
 *
 * @param configuration  The configuration the station uses.
 * @return               true, or false where it cannot be asked. */
bool say_matched(const tcs_configuration *configuration)
{
	int listening = 0, commanding = 0;
	if (tcs_configuration_matched(configuration, &listening, &commanding) !=
	    0) {
		return false;
	}
	std::printf("matched: listening %s, commanding %s\n",
	            listening ? "yes" : "no", commanding ? "yes" : "no");
	return true;
}

// Each handle, closed by its own _close when it goes.
template <typename T, void (*Close)(T *)>
struct Closer {
	void operator()(T *handle) const
	{
		Close(handle);
	}
};
using Configuration =
	std::unique_ptr<tcs_configuration,
                        Closer<tcs_configuration, tcs_configuration_close>>;
using BeaconWatch =
	std::unique_ptr<tcs_beacons, Closer<tcs_beacons, tcs_beacons_close>>;
using GatewayNode =
	std::unique_ptr<tcs_gateway, Closer<tcs_gateway, tcs_gateway_close>>;
using Client =
	std::unique_ptr<tcs_client, Closer<tcs_client, tcs_client_close>>;
using PingerHandle =
	std::unique_ptr<tcs_pinger, Closer<tcs_pinger, tcs_pinger_close>>;
using UplinkHandle =
	std::unique_ptr<tcs_uplink, Closer<tcs_uplink, tcs_uplink_close>>;

// Say what failed, and stop.
int fail(const std::string &what)
{
	std::cerr << what << ": " << tcs_last_error() << '\n';
	return 1;
}

/** Says what a status means here, by the header's own constants, so that a
 * header whose numbers had drifted from the library's would say so: done,
 * or refused and the status's name, or its number for one this library does
 * not know -- a vehicle of a later build may answer with one, and it is a
 * refusal all the same.
 *
 * @param status  The status the vehicle answered with.
 * @return        The words. */
std::string outcome(tcs_status status)
{
	const std::string name = tcs_status_name(status);
	if (status == TCS_STATUS_SUCCESS) {
		return "done";
	}
	if (!name.empty()) {
		return "refused (" + name + ")";
	}
	return "refused (status " + std::to_string(static_cast<int>(status)) +
	       ")";
}

} // namespace

/** Runs the ground station's steps in order, printing a line for each.
 *
 * @param argc  How many arguments there are, the program's name included.
 * @param argv  The arguments, as the comment at the top of this file says.
 * @return      0 when every step was done, 1 when one failed (after saying
 *              why on standard error), 2 when the arguments are wrong. */
int main(int argc, char **argv)
{
	std::string spelling;
	std::vector<std::string> named;
	bool restart = false;
	bool sending = false;
	std::string up;

	for (int i = 1; i < argc; i++) {
		const std::string arg = argv[i];
		if (arg == "--yaml" || arg == "--xml") {
			// The extension of the spelling asked for.
			const std::string asked =
				arg == "--xml" ? "xtcs" : "ytcs";
			if (!spelling.empty() && spelling != asked) {
				std::cerr << "--yaml and --xml each say which "
					     "configuration to read: give one "
					     "of them, or neither\n";
				return 2;
			}
			spelling = asked;
		} else if (arg == "--restart") {
			restart = true;
		} else if (arg.rfind("--send=", 0) == 0) {
			sending = true;
			up = arg.substr(7);
		} else if (!arg.empty() && arg[0] == '-') {
			std::cerr << arg
				  << " is not an option: the options are "
				     "--yaml, --xml, --restart and "
				     "--send=<text>\n";
			return 2;
		} else if (named.size() == 3) {
			std::cerr << arg
				  << ": a configuration, a gateway node and a "
				     "node may be named, and nothing more\n";
			return 2;
		} else {
			named.push_back(arg);
		}
	}
	const std::string path =
		named.size() > 0
			? named[0]
			: STEM + "." + (spelling.empty() ? "ytcs" : spelling);
	const std::string gateway_name =
		named.size() > 1 ? named[1] : "gateway";
	const std::string node_name = named.size() > 2 ? named[2] : "ping";

	Configuration configuration(tcs_configuration_open(path.c_str()));
	if (!configuration) {
		return fail("configuration");
	}
	std::printf("configuration: sha256 %s\n",
	            tcs_configuration_digest(configuration.get()));

	// Bound before anything is asked, so that nothing the vehicle sends in
	// answer arrives before there is anywhere for it to go.
	BeaconWatch beacons(tcs_beacons_listen(configuration.get()));
	GatewayNode gateway(
		tcs_gateway_open(configuration.get(), gateway_name.c_str()));
	Client client(tcs_client_open(configuration.get()));
	PingerHandle pinger(tcs_pinger_open(configuration.get()));
	if (!beacons || !gateway || !client || !pinger) {
		return fail("open");
	}
	// Only where there is something to send: a gateway node that binds
	// nothing aboard has no way up, and a station that sends nothing does
	// not need one.
	UplinkHandle uplink;
	if (sending) {
		uplink.reset(tcs_uplink_open(configuration.get(),
		                             gateway_name.c_str()));
		if (!uplink) {
			return fail("uplink");
		}
	}
	const auto send_up = [&]() {
		return tcs_uplink_send(
			uplink.get(),
			reinterpret_cast<const std::uint8_t *>(up.data()),
			up.size());
	};

	// Nothing but CONNECT, RESTART_ARM and RESTART goes before a match,
	// and this station has heard no beacon yet.
	const bool refused =
		tcs_client_ping(client.get()) != 0 &&
		std::string(tcs_last_error()).find("not yet matched") !=
			std::string::npos;
	std::printf("ping before a match: %s\n",
	            refused ? "refused, unsent" : "sent");
	// Nor does a datum go up, for it drives what it reaches as a command
	// does.
	if (uplink) {
		const bool held =
			send_up() != 0 &&
			std::string(tcs_last_error()).find("not yet matched") !=
				std::string::npos;
		std::printf("send before a match: %s\n",
		            held ? "refused, unsent" : "sent");
	}

	// But the two fixed queries do: what the vehicle is, and how its
	// status is laid out, which a station needs before anything else.
	tcs_status asked = TCS_STATUS_FAILURE;
	int major = 0, minor = 0, patch = 0, status_version = 0;
	if (tcs_client_query_version(client.get(), &asked, &major, &minor,
	                             &patch) != 0) {
		return fail("version");
	}
	std::printf("version before a match: %s, %d.%d.%d\n",
	            tcs_status_name(asked), major, minor, patch);
	if (tcs_client_query_status_version(client.get(), &asked,
	                                    &status_version) != 0) {
		return fail("status version");
	}
	std::printf("status version before a match: %s, %d\n",
	            tcs_status_name(asked), status_version);

	// The first beacon: what the vehicle is flying, before anything has
	// been asked of it.
	tcs_pass pass{};
	do {
		if (tcs_beacons_pass(beacons.get(), &pass) != 0) {
			return fail("beacon");
		}
		for (std::size_t w = 0;
		     w < tcs_beacons_warning_count(beacons.get()); w++) {
			std::cerr << tcs_beacons_warning(beacons.get(), w)
				  << '\n';
		}
	} while (!pass.heard);
	std::printf("beacon: %s%s, %s\n", tcs_stage_label(pass.stage),
	            pass.stage == TCS_STAGE_HEARD && pass.in_contact
	                    ? ""
	                    : " (not in contact)",
	            tcs_beacons_said(beacons.get()));

	if (!say_matched(configuration.get())) {
		return fail("matched");
	}
	int agrees = 0;
	if (tcs_client_connect(client.get(), &agrees) != 0) {
		return fail("connect");
	}
	std::printf("connect: %s\n",
	            agrees ? "agrees" : "a different configuration");
	if (!say_matched(configuration.get())) {
		return fail("matched");
	}
	if (tcs_client_ping(client.get()) != 0) {
		return fail("ping");
	}
	std::printf("ping: answered\n");

	if (uplink) {
		if (send_up() != 0) {
			return fail("send");
		}
		std::printf("sent up to %s: \"%s\"\n", gateway_name.c_str(),
		            up.c_str());
	}

	// A node id means something only once the two ends agree.
	if (agrees) {
		std::uint32_t node = 0;
		tcs_status status = TCS_STATUS_FAILURE;
		int enabled = 0;
		int thread = TCS_NO_ERROR;
		if (tcs_configuration_node_id(configuration.get(),
		                              node_name.c_str(), &node) != 0 ||
		    tcs_client_query_node(client.get(), node, &status,
		                          &enabled, &thread) != 0) {
			return fail("query");
		}
		// Why a node is stopped where nobody stopped it: its thread.
		const bool threadless = thread != TCS_NO_ERROR;
		std::printf("query %s (node %u): %s, %s%s%s\n",
		            node_name.c_str(), static_cast<unsigned>(node),
		            tcs_status_name(status),
		            status != TCS_STATUS_SUCCESS ? "refused"
		            : enabled                    ? "running"
		                                         : "stopped",
		            threadless ? ", thread " : "",
		            threadless ? tcs_error_number_name(thread) : "");

		const std::uint8_t one[] = {'1'};
		if (tcs_client_set_node(client.get(), node, "count", one,
		                        sizeof one, &status) != 0) {
			return fail("set");
		}
		// Why, where it was refused: the status alone is the same for
		// every refusal, and the reason is what says which word to
		// change.
		const char *reason = tcs_client_reason(client.get());
		std::printf("set %s count: %s%s%s\n", node_name.c_str(),
		            outcome(status).c_str(), *reason ? " -- " : "",
		            reason);

		// Whether its data is a value, a temperature, or a decision,
		// on or off, which the configuration says and its width
		// cannot.
		int values = 0, decisions = 0;
		if (tcs_configuration_sends_values(configuration.get(),
		                                   node_name.c_str(),
		                                   &values) != 0) {
			return fail("values");
		}
		if (tcs_configuration_sends_decisions(configuration.get(),
		                                      node_name.c_str(),
		                                      &decisions) != 0) {
			return fail("decisions");
		}
		std::printf("%s sends values: %s\n", node_name.c_str(),
		            values ? "yes" : "no");
		std::printf("%s sends decisions: %s\n", node_name.c_str(),
		            decisions ? "yes" : "no");

		tcs_sample taken{}, given{};
		if (tcs_client_query_node_sample(client.get(), node, &status,
		                                 &taken, &given) != 0) {
			return fail("sample");
		}
		const std::string took(
			reinterpret_cast<const char *>(taken.bytes),
			taken.length);
		std::printf("sample %s: took \"%s\" of %u bytes, %s\n",
		            node_name.c_str(), took.c_str(),
		            static_cast<unsigned>(taken.total),
		            given.moved ? "gave something" : "gave nothing");

		// How deep each thread has been into its stack, which is what
		// a configuration's thread_stack is set from.
		tcs_thread threads[TCS_THREADS_PER_ANSWER];
		tcs_memory memory{};
		std::uint32_t total = 0;
		std::size_t told = 0;
		if (tcs_client_query_threads(client.get(), 0, &status, &memory,
		                             &total, threads, &told) != 0) {
			return fail("threads");
		}
		std::printf("memory: %llu mapped, %llu resident, %llu locked\n",
		            static_cast<unsigned long long>(memory.mapped),
		            static_cast<unsigned long long>(memory.resident),
		            static_cast<unsigned long long>(memory.locked));
		std::printf(
			"where: %llu code, %llu heap in use, %llu heap "
			"free\n",
			static_cast<unsigned long long>(memory.code),
			static_cast<unsigned long long>(memory.heap_in_use),
			static_cast<unsigned long long>(memory.heap_free));
		std::printf("threads: %s, %u of %u\n", tcs_status_name(status),
		            static_cast<unsigned>(told),
		            static_cast<unsigned>(total));
		for (std::size_t at = 0; at < told; at++) {
			const tcs_thread &thread = threads[at];
			std::printf("thread %s",
			            tcs_thread_role_name(thread.role));
			if (thread.node != TCS_NO_NODE) {
				std::printf(" (node %u)",
				            static_cast<unsigned>(thread.node));
			}
			std::printf(": %u of %u bytes",
			            static_cast<unsigned>(thread.deepest),
			            static_cast<unsigned>(thread.stack));
			if (thread.node != TCS_NO_NODE) {
				std::printf(
					", built %u",
					static_cast<unsigned>(thread.built));
			}
			std::printf("\n");
		}

		// What is wrong aboard beside the nodes, asked because the
		// beacon's status flag said to.
		if (pass.ask_status) {
			tcs_vehicle_status vehicle{};
			if (tcs_client_query_status(client.get(), &status,
			                            &vehicle) != 0) {
				return fail("status");
			}
			std::printf("status: %s, segsend %s: %s\n",
			            tcs_status_name(status),
			            tcs_error_number_name(vehicle.segsend),
			            tcs_error_number_meaning(vehicle.segsend));
			std::printf("status: signals %s, nodes %s\n",
			            tcs_error_number_name(vehicle.signals),
			            tcs_error_number_name(vehicle.nodes));
		}

		// What a consolidator has sent, and how often each input went
		// into a datum held or as its default. Asked of a node that is
		// not one, it is refused, which is what this shows of a ping
		// node.
		tcs_consolidator_counts counts{};
		tcs_input_counts inputs[TCS_INPUTS_PER_ANSWER];
		std::uint32_t inputs_total = 0;
		std::size_t inputs_told = 0;
		if (tcs_client_query_consolidator(
			    client.get(), node, 0, &status, &counts,
			    &inputs_total, inputs, &inputs_told) != 0) {
			return fail("consolidator");
		}
		std::printf("consolidator %s: %s", node_name.c_str(),
		            tcs_status_name(status));
		if (status == TCS_STATUS_SUCCESS) {
			std::printf(
				", %llu sent, %u of %u inputs",
				static_cast<unsigned long long>(counts.sent),
				static_cast<unsigned>(inputs_told),
				static_cast<unsigned>(inputs_total));
		}
		std::printf("\n");
	}

	if (restart) {
		tcs_status armed = TCS_STATUS_FAILURE,
			   restarted = TCS_STATUS_FAILURE;
		// Onto this configuration, nullptr saying so: a plain
		// restart. Another configuration the vehicle holds is named by
		// its checksum, as tcs-verify prints it.
		if (tcs_client_restart_arm(client.get(), ARM_KEY, nullptr,
		                           &armed) != 0 ||
		    tcs_client_restart(client.get(), ARM_KEY, nullptr,
		                       &restarted) != 0) {
			return fail("restart");
		}
		std::printf("restart: armed %s, restarted %s\n",
		            outcome(armed).c_str(), outcome(restarted).c_str());
	}

	// The ping node, through its gateway node, and the vehicle's data from
	// that gateway node: the answer to the ping is the ping node's data, so
	// the two come in together, and whatever else the node sends with
	// it.
	if (tcs_pinger_ping(pinger.get()) != 0) {
		return fail("ping node");
	}
	std::printf("ping %s through %s: sent\n", tcs_pinger_node(pinger.get()),
	            tcs_pinger_gateway(pinger.get()));

	tcs_exchange exchange{};
	bool data_seen = false;
	for (int tries = 0; tries < 10 && !(data_seen && exchange.answered);
	     tries++) {
		tcs_datum datum{};
		const int got =
			tcs_gateway_receive(gateway.get(), 2000, &datum);
		if (got < 0) {
			return fail("data");
		}
		if (got == 0) {
			continue;
		}
		const std::string said(
			reinterpret_cast<const char *>(datum.data),
			datum.length);
		if (std::strcmp(datum.source, tcs_pinger_node(pinger.get())) ==
		            0 &&
		    said.rfind("ping #", 0) == 0) {
			if (tcs_pinger_answered(pinger.get(), datum.data,
			                        datum.length) != 0 ||
			    tcs_pinger_exchange(pinger.get(), &exchange) != 0) {
				return fail("answer");
			}
			std::printf(
				"ping %s: answered, round trip %s, up and "
				"down summing to it %s\n",
				tcs_pinger_node(pinger.get()),
				exchange.round_trip >= 0 ? "timed" : "negative",
				exchange.up + exchange.down ==
						exchange.round_trip
					? "yes"
					: "no");
		} else {
			int decisions = 0, on = 0;
			const char *unit = nullptr;
			double value = 0.0;
			data_seen = true;
			if (tcs_configuration_value_unit(configuration.get(),
			                                 datum.source,
			                                 &unit) == 0 &&
			    unit &&
			    tcs_value_in(unit, datum.data, datum.length,
			                 &value) == 0) {
				std::printf("data from %s: %.6f %s\n",
				            datum.source, value, unit);
			} else if (tcs_configuration_sends_decisions(
					   configuration.get(), datum.source,
					   &decisions) == 0 &&
			           decisions &&
			           tcs_decision_on(datum.data, datum.length,
			                           &on) == 0) {
				std::printf("data from %s: %s\n", datum.source,
				            on ? "on" : "off");
			} else {
				std::printf("data from %s: %s\n", datum.source,
				            said.c_str());
			}
		}
	}
	if (!data_seen || !exchange.answered) {
		std::printf("data: not everything arrived\n");
	}

	// Every packet from the vehicle, data and answers, in exactly one of
	// the three counts.
	tcs_counts counts{};
	if (tcs_configuration_counts(configuration.get(), &counts) != 0) {
		return fail("counts");
	}
	std::printf(
		"packets: %llu received = %llu processed + %llu "
		"malformed + %llu mismatched\n",
		static_cast<unsigned long long>(counts.received),
		static_cast<unsigned long long>(counts.processed),
		static_cast<unsigned long long>(counts.malformed),
		static_cast<unsigned long long>(counts.mismatched));
	return 0;
}
