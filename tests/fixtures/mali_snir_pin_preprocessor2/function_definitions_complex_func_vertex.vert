precision mediump float;
attribute highp vec4 dEQP_Position;
varying float out0;

#define AAA(a,b)    a*(BBB(a,b))
#define BBB(a,b)    a-b

void main()
{
    out0 = BBB(AAA(8.0/4.0, 2.0)*BBB(2.0*2.0,0.75*2.0), AAA(40.0,10.0*BBB(5.0,3.0)));
    gl_Position = dEQP_Position;

}
