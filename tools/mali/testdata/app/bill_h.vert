attribute vec2 a_q; attribute vec3 a_c; uniform mat4 view, proj; uniform float s; varying vec3 v_p; varying vec3 v_n; varying vec2 v_uv;
void main(){ vec3 r=vec3(view[0][0],view[1][0],view[2][0]), u=vec3(view[0][1],view[1][1],view[2][1]); vec3 p=a_c+(r*(a_q.x-0.5)+u*(a_q.y-0.5))*s; v_p=p; v_n=cross(r,u); v_uv=a_q; gl_Position=proj*view*vec4(p,1.0); }
