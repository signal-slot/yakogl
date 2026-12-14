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
    mediump vec4 color = vec4(1.0);
    color.z = a_in0.z + a_in1.x;
    color.w = a_in0.x - a_in1.y;
    color.zw = (vec4(color.z, c0, c1, c2) * color).zw + vec2(1.0, -3.0);
    v_color = color;
}
