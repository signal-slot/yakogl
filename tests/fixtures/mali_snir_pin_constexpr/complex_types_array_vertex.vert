precision highp float;
attribute highp vec4 dEQP_Position;
attribute float in0;
varying float out0;


void main()
{
    float a[int(max(-1.0, 2.0))];
    a[0] = -1.0;
    a[1] = in0;
    out0 = a[int(min(1.0, 2.0))];
    gl_Position = dEQP_Position;

}
