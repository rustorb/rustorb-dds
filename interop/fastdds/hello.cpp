// Hello world publisher and subscriber for Fast DDS, written against its
// public C++ API only. Used by interop/run.sh.
//
//   hello pub <domain> <count> <interval_ms> [best_effort|reliable|transient_local|filtered|lifespan [size]]
//   hello sub <domain> <count> <timeout_s> [best_effort|reliable|transient_local|filtered|lifespan [size]]
//
// The publisher waits for a matched reader, then writes <count> samples.
// The subscriber exits with 0 after <count> valid samples, with 1 on
// timeout.
//
// Best effort by default. When reliable, both sides keep every sample
// (KEEP_ALL), the publisher waits for acknowledgments before it exits and
// the subscriber checks that it gets 1, 2, 3... with none missing.
//
// transient_local is reliable and TRANSIENT_LOCAL: the publisher writes at
// once, before any subscriber is there, then waits for one and for its
// acknowledgments; the subscriber creates its reader two seconds late.
//
// lifespan is transient_local with a LIFESPAN of 1 s on the writer, and
// three batches of <count> samples. The publisher writes the first at
// once, before the subscriber's reader exists (they expire before it
// comes); once matched, the second, which the subscriber does not take for
// 3 s (they expire in its reader); and 4 s later the third. The subscriber
// must get the third batch, in order, and none of the others. Two
// things of Fast DDS 2.11 seen in this case, also between two Fast DDS
// programs: its writer stops sending to a reader once samples that reader
// has not acknowledged yet expire (so the writer here sends HEARTBEATs
// every 200 ms instead of 3 s, to have them acknowledged first), and its
// reader gives out samples that expired in it. So the Fast DDS subscriber
// takes the second batch if it comes, and checks only that the first
// does not and that the third does, whole and in order.
//
// filtered is reliable, and the subscriber reads a ContentFilteredTopic,
// "index > %0 AND message LIKE 'Hello%'" with <count> / 2 for %0: it must
// get the samples after the first <count> / 2, in order, and no others.
// Fast DDS 2.11 makes a ContentFilteredTopic only of a type whose
// TypeObject it has: run.sh builds hello_filtered with the code of
// fastddsgen -typeobject for that.
//
// The message is "Hello, world!", or with <size>, <size> letters that
// depend on the index ('a' + (i + index) % 26 for the i-th), so that the
// sample is too large for a datagram.

#include <chrono>
#include <cstdio>
#include <cstdlib>
#include <string>
#include <thread>

#include <fastdds/dds/domain/DomainParticipant.hpp>
#include <fastdds/dds/domain/DomainParticipantFactory.hpp>
#include <fastdds/dds/log/Log.hpp>
#include <fastdds/dds/publisher/DataWriter.hpp>
#include <fastdds/dds/publisher/Publisher.hpp>
#include <fastdds/dds/subscriber/DataReader.hpp>
#include <fastdds/dds/subscriber/SampleInfo.hpp>
#include <fastdds/dds/subscriber/Subscriber.hpp>
#include <fastdds/dds/topic/ContentFilteredTopic.hpp>
#include <fastdds/dds/topic/TypeSupport.hpp>

#include "HelloWorldPubSubTypes.h"
#ifdef HELLO_TYPEOBJECT
#include "HelloWorldTypeObject.h"
#endif

using namespace eprosima::fastdds::dds;

static const char* MESSAGE = "Hello, world!";
static bool reliable = false;
static bool transient_local = false;
static bool filtered = false;
static bool lifespan = false;

static void wait_for_reader(DataWriter* writer)
{
    for (int i = 0; i < 300; i++) {
        PublicationMatchedStatus st;
        writer->get_publication_matched_status(st);
        if (st.current_count > 0) {
            break;
        }
        std::this_thread::sleep_for(std::chrono::milliseconds(100));
    }
}
static long size = -1;

static std::string message(uint32_t index)
{
    if (size < 0) {
        return MESSAGE;
    }
    std::string m(static_cast<size_t>(size), 'a');
    for (long i = 0; i < size; i++) {
        m[static_cast<size_t>(i)] = static_cast<char>('a' + (i + index) % 26);
    }
    return m;
}

// Writes samples from .. from + count - 1 at once.
static bool write_batch(DataWriter* writer, int from, int count)
{
    for (int i = from; i < from + count; i++) {
        HelloWorld::Greeting g;
        g.index(static_cast<uint32_t>(i));
        g.message(message(static_cast<uint32_t>(i)));
        if (!writer->write(&g)) {
            std::fprintf(stderr, "fastdds: write failed\n");
            return false;
        }
        std::printf("fastdds: sent %d\n", i);
        std::fflush(stdout);
    }
    return true;
}

static bool wait_for_acks(DataWriter* writer)
{
    if (writer->wait_for_acknowledgments(eprosima::fastrtps::Duration_t(30, 0)) != ReturnCode_t::RETCODE_OK) {
        std::fprintf(stderr, "fastdds: wait_for_acknowledgments failed\n");
        return false;
    }
    return true;
}

// The three batches of the lifespan case.
static int publish_batches(DataWriter* writer, int count)
{
    if (!write_batch(writer, 1, count)) {
        return 1;
    }
    wait_for_reader(writer);
    std::this_thread::sleep_for(std::chrono::milliseconds(500));
    if (!write_batch(writer, count + 1, count) || !wait_for_acks(writer)) {
        return 1;
    }
    std::this_thread::sleep_for(std::chrono::seconds(4));
    if (!write_batch(writer, 2 * count + 1, count) || !wait_for_acks(writer)) {
        return 1;
    }
    std::printf("fastdds: all acknowledged\n");
    return 0;
}

static int publish(DomainParticipant* pp, Topic* topic, int count, int interval_ms)
{
    Publisher* pub = pp->create_publisher(PUBLISHER_QOS_DEFAULT);
    DataWriterQos qos = DATAWRITER_QOS_DEFAULT;
    if (reliable) {
        qos.reliability().kind = RELIABLE_RELIABILITY_QOS;
        qos.history().kind = KEEP_ALL_HISTORY_QOS;
    } else {
        qos.reliability().kind = BEST_EFFORT_RELIABILITY_QOS;
    }
    qos.durability().kind = transient_local ? TRANSIENT_LOCAL_DURABILITY_QOS : VOLATILE_DURABILITY_QOS;
    if (lifespan) {
        qos.lifespan().duration = eprosima::fastrtps::Duration_t(1, 0);
        qos.reliable_writer_qos().times.heartbeatPeriod = eprosima::fastrtps::Duration_t(0, 200000000);
    }
    DataWriter* writer = pub->create_datawriter(topic, qos);
    if (writer == nullptr) {
        std::fprintf(stderr, "fastdds: create_datawriter failed\n");
        return 1;
    }
    if (lifespan) {
        return publish_batches(writer, count);
    }
    if (!transient_local) {
        wait_for_reader(writer);
        // Give the reader time to match this writer too.
        std::this_thread::sleep_for(std::chrono::milliseconds(500));
    }
    for (int i = 1; i <= count; i++) {
        HelloWorld::Greeting g;
        g.index(static_cast<uint32_t>(i));
        g.message(message(static_cast<uint32_t>(i)));
        if (!writer->write(&g)) {
            std::fprintf(stderr, "fastdds: write failed\n");
            return 1;
        }
        std::printf("fastdds: sent %d\n", i);
        std::fflush(stdout);
        std::this_thread::sleep_for(std::chrono::milliseconds(interval_ms));
    }
    if (transient_local) {
        wait_for_reader(writer);
    }
    if (reliable) {
        if (writer->wait_for_acknowledgments(eprosima::fastrtps::Duration_t(30, 0)) !=
            ReturnCode_t::RETCODE_OK) {
            std::fprintf(stderr, "fastdds: wait_for_acknowledgments failed\n");
            return 1;
        }
        std::printf("fastdds: all acknowledged\n");
    }
    return 0;
}

static int subscribe(DomainParticipant* pp, Topic* topic, int count, int timeout_s)
{
    Subscriber* sub = pp->create_subscriber(SUBSCRIBER_QOS_DEFAULT);
    DataReaderQos qos = DATAREADER_QOS_DEFAULT;
    qos.reliability().kind = reliable ? RELIABLE_RELIABILITY_QOS : BEST_EFFORT_RELIABILITY_QOS;
    qos.history().kind = KEEP_ALL_HISTORY_QOS;
    qos.durability().kind = transient_local ? TRANSIENT_LOCAL_DURABILITY_QOS : VOLATILE_DURABILITY_QOS;
    if (transient_local) {
        std::this_thread::sleep_for(std::chrono::seconds(2)); // join late
    }
    // With a filter, the first `skip` samples are not to come; with a
    // lifespan, the first two batches.
    int skip = filtered ? count / 2 : lifespan ? 2 * count : 0;
    if (lifespan) {
        count = 3 * count;
    }
    TopicDescription* description = topic;
    if (filtered) {
        description = pp->create_contentfilteredtopic(
            "hello_world_filtered", topic, "index > %0 AND message LIKE 'Hello%'",
            {std::to_string(skip)});
        if (description == nullptr) {
            std::fprintf(stderr, "fastdds: create_contentfilteredtopic failed\n");
            return 1;
        }
    }
    DataReader* reader = sub->create_datareader(description, qos);
    if (reader == nullptr) {
        std::fprintf(stderr, "fastdds: create_datareader failed\n");
        return 1;
    }
    int got = 0;
    auto deadline = std::chrono::steady_clock::now() + std::chrono::seconds(timeout_s);
    if (lifespan) {
        for (;;) {
            SubscriptionMatchedStatus st;
            reader->get_subscription_matched_status(st);
            if (st.current_count > 0) {
                break;
            }
            if (std::chrono::steady_clock::now() > deadline) {
                std::fprintf(stderr, "fastdds: no publisher\n");
                return 1;
            }
            std::this_thread::sleep_for(std::chrono::milliseconds(100));
        }
        // The second batch comes, and expires untaken.
        std::this_thread::sleep_for(std::chrono::seconds(3));
    }
    while (got < count - skip && std::chrono::steady_clock::now() < deadline) {
        HelloWorld::Greeting g;
        SampleInfo info;
        if (reader->take_next_sample(&g, &info) == ReturnCode_t::RETCODE_OK) {
            if (!info.valid_data) {
                continue;
            }
            if (g.message() != message(g.index())) {
                std::fprintf(stderr, "fastdds: bad message \"%.40s\" (%zu octets) for %u\n",
                             g.message().c_str(), g.message().size(), g.index());
                return 1;
            }
            std::printf("fastdds: received %u\n", g.index());
            std::fflush(stdout);
            if (lifespan && g.index() > static_cast<uint32_t>(count / 3) && g.index() <= static_cast<uint32_t>(skip) &&
                got == 0) {
                continue; // the second batch, which Fast DDS does not expire
            }
            got++;
            if (reliable && g.index() != static_cast<uint32_t>(got + skip)) {
                std::fprintf(stderr, "fastdds: expected %d, got %u\n", got + skip, g.index());
                return 1;
            }
        } else {
            std::this_thread::sleep_for(std::chrono::milliseconds(20));
        }
    }
    if (got < count - skip) {
        std::fprintf(stderr, "fastdds: got %d of %d samples\n", got, count - skip);
        return 1;
    }
    return 0;
}

int main(int argc, char** argv)
{
    // FASTDDS_LOG=warning or info shows more of what Fast DDS logs.
    if (const char* v = std::getenv("FASTDDS_LOG")) {
        using eprosima::fastdds::dds::Log;
        Log::SetVerbosity(std::string(v) == "info" ? Log::Info : Log::Warning);
    }
    if (argc < 5 || argc > 7) {
        std::fprintf(stderr,
                     "usage: %s pub|sub <domain> <count> <interval_ms|timeout_s> [best_effort|reliable|transient_local|filtered|lifespan [size]]\n",
                     argv[0]);
        return 2;
    }
    lifespan = argc >= 6 && std::string(argv[5]) == "lifespan";
    transient_local = lifespan || (argc >= 6 && std::string(argv[5]) == "transient_local");
    filtered = argc >= 6 && std::string(argv[5]) == "filtered";
    reliable = transient_local || filtered || (argc >= 6 && std::string(argv[5]) == "reliable");
    if (argc == 7) {
        size = std::atol(argv[6]);
    }
    int domain = std::atoi(argv[2]);
    int count = std::atoi(argv[3]);
    int arg = std::atoi(argv[4]);
    // The participant QoS of the profiles file (DDS Security), with large
    // samples a receive buffer of 4 MiB: with the system's default
    // (208 KiB on Linux) one 300,000-octet sample, sent at once as
    // DATA_FRAGs, overflows it, and best effort loses nearly every sample.
    // rustorb-dds asks for 4 MiB too.
    // The profiles are otherwise loaded only by create_participant.
    DomainParticipantFactory::get_instance()->load_profiles();
    DomainParticipantQos pqos = DomainParticipantFactory::get_instance()->get_default_participant_qos();
    if (size >= 0) {
        pqos.transport().listen_socket_buffer_size = 4 << 20;
    }
    DomainParticipant* pp = DomainParticipantFactory::get_instance()->create_participant(domain, pqos);
    if (pp == nullptr) {
        std::fprintf(stderr, "fastdds: create_participant failed\n");
        return 1;
    }
#ifdef HELLO_TYPEOBJECT
    registerHelloWorldTypes();
#endif
    TypeSupport type(new HelloWorld::GreetingPubSubType());
    type.register_type(pp);
    Topic* topic = pp->create_topic("hello_world", type.get_type_name(), TOPIC_QOS_DEFAULT);
    int rc = std::string(argv[1]) == "pub" ? publish(pp, topic, count, arg)
                                           : subscribe(pp, topic, count, arg);
    pp->delete_contained_entities();
    DomainParticipantFactory::get_instance()->delete_participant(pp);
    return rc;
}
