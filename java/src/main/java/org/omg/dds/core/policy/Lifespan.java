// rustorb-dds's subset of the Java 5 Language PSM for DDS (OMG
// formal/2013-11-02), on the C ABI of rustorb-dds (see docs/java.md).
//
// Licensed under MIT OR Apache-2.0, like the rest of rustorb-dds.

package org.omg.dds.core.policy;

import java.util.concurrent.TimeUnit;
import org.omg.dds.core.Duration;

/** LIFESPAN: how long after its source timestamp a sample is given out. */
public interface Lifespan extends QosPolicy.ForTopic, QosPolicy.ForDataWriter {
    public Duration getDuration();

    public Lifespan withDuration(Duration duration);

    public Lifespan withDuration(long duration, TimeUnit unit);
}
