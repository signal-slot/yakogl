precision highp float;
attribute highp vec4 dEQP_Position;
varying float out0;


void main()
{
    const float a = 6.0/3.5 + 1.8*2.6 - 4.2;
    out0 = a;
    gl_Position = dEQP_Position;

}
