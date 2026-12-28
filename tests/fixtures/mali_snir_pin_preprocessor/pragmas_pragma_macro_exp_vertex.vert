#define off    INVALID
/* pragma line not macro expanded */
#pragma debug(off)

        precision mediump float;
        attribute highp vec4 dEQP_Position;
varying float out0;

        void main()
        {
            out0 = 1.0;
            gl_Position = dEQP_Position;

        }
    