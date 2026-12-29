precision mediump float;
attribute highp vec4 dEQP_Position;
varying float out0;

void main()
{
#define AAA asdf

#if defined AAA && !defined(BBB)
    out0 = 1.0;
#else
    out0 = 0.0;
#endif
    gl_Position = dEQP_Position;

}
