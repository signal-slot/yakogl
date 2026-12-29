#define AAA
        precision mediump float;
        attribute highp vec4 dEQP_Position;
varying float out0;

        void main()
        {
#ifdef AAA
            out0 = 1.0;
#else
            out0 = -1.0;
#endif
            gl_Position = dEQP_Position;

        }
    