precision highp float;
attribute highp vec4 dEQP_Position;
varying float out0;


void main()
{
    const float a = false ? 0.0 : (true ? 5.3 : 1.0);
    out0 = a;
    gl_Position = dEQP_Position;

}
