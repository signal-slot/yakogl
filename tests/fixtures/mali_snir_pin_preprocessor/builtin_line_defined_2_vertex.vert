precision mediump float;
attribute highp vec4 dEQP_Position;
varying vec4 out0;

void main()
{
#define A 10
#line 234 A
    out0 = vec4(__LINE__, __LINE__, __FILE__, __FILE__);
    gl_Position = dEQP_Position;

}
