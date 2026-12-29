precision mediump float;
attribute highp vec4 dEQP_Position;
varying float out0;

void main()
{
#if 0
    out0 = -1.0;
#elif 0
    out0 = -2.0;
#else
    out0 = 1.0;
#endif
    gl_Position = dEQP_Position;

}
