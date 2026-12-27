attribute highp vec4 a_position;
varying mediump vec4 v_color;
attribute mediump vec4 a_coords;
const mediump mat4 in1 = mat4(1.2, 0.1, -0.2, 0.1, -0.2, 0.8, 0.1, 0.2, 0.4, -0.1, -1.1, 0.3, 0.1, -0.2, 0.3, 0.9);

void main (void)
{
    gl_Position = a_position;
    mediump vec4 res = a_coords * in1;
    v_color = vec4(res.x, res.y, res.z+res.w, 1.0);
}
