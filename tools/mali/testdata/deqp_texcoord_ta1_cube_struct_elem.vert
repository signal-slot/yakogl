attribute highp vec4 a_position;
attribute mediump vec3 a_dir;
varying mediump vec3 v_dir;

void main (void)
{
    gl_Position = a_position;
    v_dir = a_dir;
}
