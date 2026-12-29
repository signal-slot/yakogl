precision mediump float;
attribute highp vec4 dEQP_Position;
varying float out0;

#define VALUE 1.0
#define FUNCTION(VALUE, B)    (VALUE-B)

void main()
{
    out0 = FUNCTION(3.0, 2.0);
    gl_Position = dEQP_Position;

}
