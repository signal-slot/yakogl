precision mediump float;
attribute highp vec4 dEQP_Position;
varying float out0;

#define VALUE /* current
            value */ 4.2

void main()
{
    out0 = VALUE;
    gl_Position = dEQP_Position;

}
