attribute highp vec4 a_position;
attribute highp vec4 a_in0;
attribute highp vec4 a_in1;
varying mediump vec4 v_color;

void main()
{
    gl_Position = a_position;
    const mediump float c0 = -1.0;
    const mediump float c1 = -2.0;
    const mediump float c2 = 9.0;
    highp int in0 = int(a_in0.z);
    highp int in1 = int(a_in1.x);
    mediump vec4 color = vec4(1.0);
    color.z = float(in0 + in1);
    color.w = float(in0 - in1);
    color.zw = (vec4(color.z, c0, c1, c2) * color).zw + 0.5;
    v_color = color;
}
