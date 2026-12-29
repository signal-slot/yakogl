precision highp float;
attribute highp vec4 dEQP_Position;
varying float out0;


void main()
{
    const float a = float(int(bool(true)));
    out0 = a;
    gl_Position = dEQP_Position;

}
