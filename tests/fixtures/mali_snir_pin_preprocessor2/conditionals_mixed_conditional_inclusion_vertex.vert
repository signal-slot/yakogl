precision mediump float;
attribute highp vec4 dEQP_Position;
varying float out0;

void main()
{
#ifndef AAA
    out0 = 1.0;
#elif 1
    out0 = -1.0;
#endif
    gl_Position = dEQP_Position;

}
