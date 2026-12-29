precision mediump float;
attribute highp vec4 dEQP_Position;
varying float out0;


# define VALUE(a)

void main()
{
    out0 = VALUE(2.0) - 1.0;
    gl_Position = dEQP_Position;

}
