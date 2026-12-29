varying highp mat3 v_mat3;
varying highp vec3 v_coords;

void main (void)
{
    highp vec3 res = v_mat3 * v_coords;
    gl_FragColor = vec4(res, 1.0);
}
