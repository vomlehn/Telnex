/*
 * A ground station in C, on tcsmoc-c.h.
 *
 * What a ground station does, in the order it does it: read the
 * configuration, wait for the vehicle's first beacon, which matches the
 * station for listening, connect, which matches it for commanding, and ping,
 * ask about a node and set one of its attributes, send a datum up to a
 * gateway node, ping the vehicle's ping node and time the answer, take the
 * vehicle's data from a gateway node, showing a value as a temperature, and
 * say what it has received. Each step prints one line, and the same program in
 * C++ -- ground.cpp -- prints the same lines.
 *
 * Arguments, all optional: --yaml or --xml, but not both, saying which of
 * the example's two configuration files to read (YAML where neither is
 * given); --restart, to arm a restart of the vehicle and restart it, which a
 * station does only when it means to; --send=<text>, to send the text up
 * to the gateway node, which leaves it by its moc-out links for the
 * nodes they reach; the configuration; the gateway node to take data from
 * and send to; and the node to ask about. Run from the repository's root
 * none need be given, and it watches the ping example.
 *
 *     cc ground.c -Iinclude target/debug/libtcsmoc_c.a -lpthread -ldl -lm
 */

#include <stdio.h>
#include <string.h>

#include "tcsmoc-c.h"

/* The example's configuration, without its extension. */
static const char *const STEM = "examples/ping/ping";

/* The key a restart is armed with, which the restart must carry. */
static const uint64_t ARM_KEY = 0x1234;

/** Says whether the station is matched with the vehicle, for listening and
 * for commanding.
 *
 * @param configuration  The configuration the station uses.
 * @return               0, or -1 where it cannot be asked. */
static int say_matched(const tcs_configuration *configuration)
{
	int listening = 0, commanding = 0;
	if (tcs_configuration_matched(configuration, &listening, &commanding) !=
	    0) {
		return -1;
	}
	printf("matched: listening %s, commanding %s\n",
	       listening ? "yes" : "no", commanding ? "yes" : "no");
	return 0;
}

/* Say what failed, and stop. */
static int fail(const char *what)
{
	fprintf(stderr, "%s: %s\n", what, tcs_last_error());
	return 1;
}

/* The most an outcome takes to say, its NUL included. */
#define OUTCOME_BYTES 40

/** Says what a status means here, by the header's own constants, so that a
 * header whose numbers had drifted from the library's would say so: done,
 * or refused and the status's name, or its number for one this library does
 * not know -- a vehicle of a later build may answer with one, and it is a
 * refusal all the same.
 *
 * @param status  The status the vehicle answered with.
 * @param said    Where the words are written: room for OUTCOME_BYTES.
 * @return        said. */
static const char *outcome(tcs_status status, char *said)
{
	const char *name = tcs_status_name(status);

	if (status == TCS_STATUS_SUCCESS) {
		snprintf(said, OUTCOME_BYTES, "done");
	} else if (*name) {
		snprintf(said, OUTCOME_BYTES, "refused (%s)", name);
	} else {
		snprintf(said, OUTCOME_BYTES, "refused (status %d)",
		         (int)status);
	}
	return said;
}

/** Runs the ground station's steps in order, printing a line for each.
 *
 * @param argc  How many arguments there are, the program's name included.
 * @param argv  The arguments, as the comment at the top of this file says.
 * @return      0 when every step was done, 1 when one failed (after saying
 *              why on standard error), 2 when the arguments are wrong. */
int main(int argc, char **argv)
{
	const char *spelling = NULL;
	const char *named[3] = {NULL, NULL, NULL};
	int count = 0;
	int restart = 0;
	const char *up = NULL;
	char stem_path[512];

	for (int i = 1; i < argc; i++) {
		if (strcmp(argv[i], "--yaml") == 0 ||
		    strcmp(argv[i], "--xml") == 0) {
			/* The extension of the spelling asked for. */
			const char *asked =
				strcmp(argv[i], "--xml") == 0 ? "xtcs" : "ytcs";
			if (spelling != NULL && strcmp(spelling, asked) != 0) {
				fprintf(stderr,
				        "--yaml and --xml each say which "
				        "configuration to read: give one of "
				        "them, or neither\n");
				return 2;
			}
			spelling = asked;
		} else if (strcmp(argv[i], "--restart") == 0) {
			restart = 1;
		} else if (strncmp(argv[i], "--send=", 7) == 0) {
			up = argv[i] + 7;
		} else if (argv[i][0] == '-') {
			fprintf(stderr,
			        "%s is not an option: the options are "
			        "--yaml, --xml, --restart and --send=<text>\n",
			        argv[i]);
			return 2;
		} else if (count == 3) {
			fprintf(stderr,
			        "%s: a configuration, a gateway node and a "
			        "node may be named, and nothing more\n",
			        argv[i]);
			return 2;
		} else {
			named[count++] = argv[i];
		}
	}
	if (named[0] == NULL) {
		snprintf(stem_path, sizeof stem_path, "%s.%s", STEM,
		         spelling ? spelling : "ytcs");
		named[0] = stem_path;
	}
	const char *path = named[0];
	const char *gateway_name = named[1] ? named[1] : "gateway";
	const char *node_name = named[2] ? named[2] : "ping";

	tcs_configuration *configuration = tcs_configuration_open(path);
	if (configuration == NULL) {
		return fail("configuration");
	}
	printf("configuration: sha256 %s\n",
	       tcs_configuration_digest(configuration));

	/* Bound before anything is asked, so that nothing the vehicle sends in
	 * answer arrives before there is anywhere for it to go. */
	tcs_beacons *beacons = tcs_beacons_listen(configuration);
	tcs_gateway *gateway = tcs_gateway_open(configuration, gateway_name);
	tcs_client *client = tcs_client_open(configuration);
	tcs_pinger *pinger = tcs_pinger_open(configuration);
	if (beacons == NULL || gateway == NULL || client == NULL ||
	    pinger == NULL) {
		return fail("open");
	}
	/* Only where there is something to send: a gateway node that binds
	 * nothing aboard has no way up, and a station that sends nothing does
	 * not need one. */
	tcs_uplink *uplink = NULL;
	if (up != NULL) {
		uplink = tcs_uplink_open(configuration, gateway_name);
		if (uplink == NULL) {
			return fail("uplink");
		}
	}

	/* Nothing but CONNECT, RESTART_ARM and RESTART goes before a match,
	 * and this station has heard no beacon yet. */
	printf("ping before a match: %s\n",
	       tcs_client_ping(client) != 0 && strstr(tcs_last_error(),
	                                              "not yet matched") != NULL
	               ? "refused, unsent"
	               : "sent");
	/* Nor does a datum go up, for it drives what it reaches as a command
	 * does. */
	if (uplink != NULL) {
		printf("send before a match: %s\n",
		       tcs_uplink_send(uplink, (const uint8_t *)up,
		                       strlen(up)) != 0 &&
		                       strstr(tcs_last_error(),
		                              "not yet matched") != NULL
		               ? "refused, unsent"
		               : "sent");
	}

	/* But the two fixed queries do: what the vehicle is, and how its
	 * status is laid out, which a station needs before anything else. */
	tcs_status asked = TCS_STATUS_FAILURE;
	int major = 0, minor = 0, patch = 0, status_version = 0;
	if (tcs_client_query_version(client, &asked, &major, &minor, &patch) !=
	    0) {
		return fail("version");
	}
	printf("version before a match: %s, %d.%d.%d\n", tcs_status_name(asked),
	       major, minor, patch);
	if (tcs_client_query_status_version(client, &asked, &status_version) !=
	    0) {
		return fail("status version");
	}
	printf("status version before a match: %s, %d\n",
	       tcs_status_name(asked), status_version);

	/* The first beacon: what the vehicle is flying, before anything has
	 * been asked of it. */
	tcs_pass pass;
	do {
		if (tcs_beacons_pass(beacons, &pass) != 0) {
			return fail("beacon");
		}
		for (size_t w = 0; w < tcs_beacons_warning_count(beacons);
		     w++) {
			fprintf(stderr, "%s\n",
			        tcs_beacons_warning(beacons, w));
		}
	} while (!pass.heard);
	printf("beacon: %s%s, %s\n", tcs_stage_label(pass.stage),
	       pass.stage == TCS_STAGE_HEARD && pass.in_contact
	               ? ""
	               : " (not in contact)",
	       tcs_beacons_said(beacons));

	if (say_matched(configuration) != 0) {
		return fail("matched");
	}
	int agrees = 0;
	if (tcs_client_connect(client, &agrees) != 0) {
		return fail("connect");
	}
	printf("connect: %s\n",
	       agrees ? "agrees" : "a different configuration");
	if (say_matched(configuration) != 0) {
		return fail("matched");
	}
	if (tcs_client_ping(client) != 0) {
		return fail("ping");
	}
	printf("ping: answered\n");

	if (uplink != NULL) {
		if (tcs_uplink_send(uplink, (const uint8_t *)up, strlen(up)) !=
		    0) {
			return fail("send");
		}
		printf("sent up to %s: \"%s\"\n", gateway_name, up);
	}

	/* A node id means something only once the two ends agree. */
	if (agrees) {
		uint32_t node = 0;
		tcs_status status = TCS_STATUS_FAILURE;
		int enabled = 0;
		int thread = TCS_NO_ERROR;
		if (tcs_configuration_node_id(configuration, node_name,
		                              &node) != 0 ||
		    tcs_client_query_node(client, node, &status, &enabled,
		                          &thread) != 0) {
			return fail("query");
		}
		/* Why a node is stopped where nobody stopped it: its thread. */
		printf("query %s (node %u): %s, %s%s%s\n", node_name,
		       (unsigned)node, tcs_status_name(status),
		       status != TCS_STATUS_SUCCESS ? "refused"
		       : enabled                    ? "running"
		                                    : "stopped",
		       thread != TCS_NO_ERROR ? ", thread " : "",
		       thread != TCS_NO_ERROR ? tcs_error_number_name(thread)
		                              : "");

		static const uint8_t one[] = {'1'};
		if (tcs_client_set_node(client, node, "count", one, sizeof one,
		                        &status) != 0) {
			return fail("set");
		}
		/* Why, where it was refused: the status alone is the same for
		 * every refusal, and the reason is what says which word to
		 * change. */
		char said[OUTCOME_BYTES];
		printf("set %s count: %s%s%s\n", node_name,
		       outcome(status, said),
		       *tcs_client_reason(client) ? " -- " : "",
		       tcs_client_reason(client));

		tcs_sample taken, given;
		if (tcs_client_query_node_sample(client, node, &status, &taken,
		                                 &given) != 0) {
			return fail("sample");
		}
		/* Whether its data is a value, a temperature, or a decision,
		 * on or off, which the configuration says and its width
		 * cannot. */
		int values = 0, decisions = 0;
		if (tcs_configuration_sends_values(configuration, node_name,
		                                   &values) != 0) {
			return fail("values");
		}
		if (tcs_configuration_sends_decisions(configuration, node_name,
		                                      &decisions) != 0) {
			return fail("decisions");
		}
		printf("%s sends values: %s\n", node_name,
		       values ? "yes" : "no");
		printf("%s sends decisions: %s\n", node_name,
		       decisions ? "yes" : "no");

		printf("sample %s: took \"%.*s\" of %u bytes, %s\n", node_name,
		       (int)taken.length, (const char *)taken.bytes,
		       (unsigned)taken.total,
		       given.moved ? "gave something" : "gave nothing");

		/* How deep each thread has been into its stack, which is what
		 * a configuration's thread_stack is set from. */
		tcs_thread threads[TCS_THREADS_PER_ANSWER];
		tcs_memory memory;
		uint32_t total = 0;
		size_t told = 0;
		if (tcs_client_query_threads(client, 0, &status, &memory,
		                             &total, threads, &told) != 0) {
			return fail("threads");
		}
		printf("memory: %llu mapped, %llu resident, %llu locked\n",
		       (unsigned long long)memory.mapped,
		       (unsigned long long)memory.resident,
		       (unsigned long long)memory.locked);
		printf("where: %llu code, %llu heap in use, %llu heap free\n",
		       (unsigned long long)memory.code,
		       (unsigned long long)memory.heap_in_use,
		       (unsigned long long)memory.heap_free);
		printf("threads: %s, %u of %u\n", tcs_status_name(status),
		       (unsigned)told, (unsigned)total);
		for (size_t at = 0; at < told; at++) {
			const tcs_thread *thread = &threads[at];
			printf("thread %s", tcs_thread_role_name(thread->role));
			if (thread->node != TCS_NO_NODE) {
				printf(" (node %u)", (unsigned)thread->node);
			}
			printf(": %u of %u bytes", (unsigned)thread->deepest,
			       (unsigned)thread->stack);
			if (thread->node != TCS_NO_NODE) {
				printf(", built %u", (unsigned)thread->built);
			}
			printf("\n");
		}

		/* What is wrong aboard beside the nodes, asked because the
		 * beacon's status flag said to. */
		if (pass.ask_status) {
			tcs_vehicle_status vehicle;
			if (tcs_client_query_status(client, &status,
			                            &vehicle) != 0) {
				return fail("status");
			}
			printf("status: %s, segsend %s: %s\n",
			       tcs_status_name(status),
			       tcs_error_number_name(vehicle.segsend),
			       tcs_error_number_meaning(vehicle.segsend));
			printf("status: signals %s, nodes %s\n",
			       tcs_error_number_name(vehicle.signals),
			       tcs_error_number_name(vehicle.nodes));
		}

		/* What a consolidator has sent, and how often each input went
		 * into a datum held or none. Asked of a node that is not one,
		 * it is refused, which is what this shows of a ping node. */
		tcs_consolidator_counts counts;
		tcs_input_counts inputs[TCS_INPUTS_PER_ANSWER];
		uint32_t inputs_total = 0;
		size_t inputs_told = 0;
		if (tcs_client_query_consolidator(client, node, 0, &status,
		                                  &counts, &inputs_total,
		                                  inputs, &inputs_told) != 0) {
			return fail("consolidator");
		}
		printf("consolidator %s: %s", node_name,
		       tcs_status_name(status));
		if (status == TCS_STATUS_SUCCESS) {
			printf(", %llu sent, %u of %u inputs",
			       (unsigned long long)counts.sent,
			       (unsigned)inputs_told, (unsigned)inputs_total);
		}
		printf("\n");
	}

	if (restart) {
		tcs_status armed = TCS_STATUS_FAILURE,
			   restarted = TCS_STATUS_FAILURE;
		/* Onto this configuration, NULL saying so: a plain restart.
		 * Another configuration the vehicle holds is named by its
		 * checksum, as tcs-verify prints it. */
		if (tcs_client_restart_arm(client, ARM_KEY, NULL, &armed) !=
		            0 ||
		    tcs_client_restart(client, ARM_KEY, NULL, &restarted) !=
		            0) {
			return fail("restart");
		}
		char said_armed[OUTCOME_BYTES], said_restarted[OUTCOME_BYTES];
		printf("restart: armed %s, restarted %s\n",
		       outcome(armed, said_armed),
		       outcome(restarted, said_restarted));
	}

	/* The ping node, through its gateway node, and the vehicle's data from
	 * that gateway node: the answer to the ping is the ping node's data, so
	 * the two come in together, and whatever else the node sends with
	 * it. */
	if (tcs_pinger_ping(pinger) != 0) {
		return fail("ping node");
	}
	printf("ping %s through %s: sent\n", tcs_pinger_node(pinger),
	       tcs_pinger_gateway(pinger));

	tcs_exchange exchange;
	int data_seen = 0;
	exchange.answered = 0;
	for (int tries = 0; tries < 10 && !(data_seen && exchange.answered);
	     tries++) {
		tcs_datum datum;
		int got = tcs_gateway_receive(gateway, 2000, &datum);
		if (got < 0) {
			return fail("data");
		}
		if (got == 0) {
			continue;
		}
		if (strcmp(datum.source, tcs_pinger_node(pinger)) == 0 &&
		    strncmp((const char *)datum.data, "ping #", 6) == 0) {
			if (tcs_pinger_answered(pinger, datum.data,
			                        datum.length) != 0 ||
			    tcs_pinger_exchange(pinger, &exchange) != 0) {
				return fail("answer");
			}
			printf("ping %s: answered, round trip %s, up and down "
			       "summing to it %s\n",
			       tcs_pinger_node(pinger),
			       exchange.round_trip >= 0 ? "timed" : "negative",
			       exchange.up + exchange.down ==
			                       exchange.round_trip
			               ? "yes"
			               : "no");
		} else {
			int decisions = 0, on = 0;
			const char *unit = NULL;
			double value = 0.0;
			data_seen = 1;
			if (tcs_configuration_value_unit(
				    configuration, datum.source, &unit) == 0 &&
			    unit &&
			    tcs_value_in(unit, datum.data, datum.length,
			                 &value) == 0) {
				printf("data from %s: %.6f %s\n", datum.source,
				       value, unit);
			} else if (tcs_configuration_sends_decisions(
					   configuration, datum.source,
					   &decisions) == 0 &&
			           decisions &&
			           tcs_decision_on(datum.data, datum.length,
			                           &on) == 0) {
				printf("data from %s: %s\n", datum.source,
				       on ? "on" : "off");
			} else {
				printf("data from %s: %.*s\n", datum.source,
				       (int)datum.length,
				       (const char *)datum.data);
			}
		}
	}
	if (!data_seen || !exchange.answered) {
		printf("data: not everything arrived\n");
	}

	/* Every packet from the vehicle, data and answers, in exactly one of
	 * the three counts. */
	tcs_counts counts;
	if (tcs_configuration_counts(configuration, &counts) != 0) {
		return fail("counts");
	}
	printf("packets: %llu received = %llu processed + %llu malformed + "
	       "%llu mismatched\n",
	       (unsigned long long)counts.received,
	       (unsigned long long)counts.processed,
	       (unsigned long long)counts.malformed,
	       (unsigned long long)counts.mismatched);

	tcs_uplink_close(uplink);
	tcs_pinger_close(pinger);
	tcs_client_close(client);
	tcs_gateway_close(gateway);
	tcs_beacons_close(beacons);
	tcs_configuration_close(configuration);
	return 0;
}
