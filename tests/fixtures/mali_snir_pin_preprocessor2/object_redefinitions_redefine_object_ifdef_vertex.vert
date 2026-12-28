precision mediump float;
attribute highp vec4 dEQP_Position;
varying float out0;

#define ADEFINE 1
#define ADEFINE 1

#ifdef ADEFINE
#define VALUE 1.0
#else
#define VALUE 0.0
#endif

void main()
{
    out0 = VALUE;
    gl_Position = dEQP_Position;

}
