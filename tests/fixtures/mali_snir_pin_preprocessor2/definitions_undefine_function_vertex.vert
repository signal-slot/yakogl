precision mediump float;
attribute highp vec4 dEQP_Position;
varying float out0;

#define        FUNCTION(a,b) a+b
#undef        FUNCTION
#define        FUNCTION(a,b) a-b

void main()
{
    out0 = FUNCTION(3.0, 2.0);
    gl_Position = dEQP_Position;

}
