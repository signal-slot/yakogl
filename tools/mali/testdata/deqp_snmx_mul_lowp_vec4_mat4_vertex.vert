attribute highp vec4 a_position;
varying mediump vec4 v_color;
attribute lowp vec4 a_coords;
attribute lowp mat4 a_mat4;

void main (void)
{
    gl_Position = a_position;
    lowp vec4 res = a_coords * a_mat4;
    v_color = vec4(res.x, res.y, res.z+res.w, 1.0);
}
