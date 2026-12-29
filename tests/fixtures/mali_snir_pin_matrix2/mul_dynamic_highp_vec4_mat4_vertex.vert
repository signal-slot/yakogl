attribute highp vec4 a_position;
varying mediump vec4 v_color;
attribute highp vec4 a_coords;
attribute highp mat4 a_mat4;

void main (void)
{
    gl_Position = a_position;
    highp vec4 res = a_coords * a_mat4;
    v_color = vec4(res.x, res.y, res.z+res.w, 1.0);
}
