precision mediump float;
attribute highp vec4 dEQP_Position;
varying float out0;

#define FUNC(A) A
#define A 2.0

void main()
{
    out0 = FUNC(A - 1.0);
    gl_Position = dEQP_Position;

}
