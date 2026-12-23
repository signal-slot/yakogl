varying highp vec3 v_coords;
varying highp mat3 v_mat3;

void main (void)
{
    highp vec3 res = v_coords * v_mat3;
    gl_FragColor = vec4(res, 1.0);
}
